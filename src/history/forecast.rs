//! Runtime is an extrapolation of observed discharge, never a countdown.
use super::*;
use crate::Component;

mod guidance;
mod recent;
pub use guidance::Guidance;
pub use recent::Recent;
#[cfg(test)]
mod long_tests;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    pub part: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guidance: Option<Guidance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent: Option<Recent>,
    pub runtime_checks: cycles::Validation,
    pub trend: Option<trend::Report>,
    pub learning: Option<habits::Learning>,
    pub hours: Option<f64>,
    pub low_hours: Option<f64>,
    pub high_hours: Option<f64>,
    pub full_hours: Option<f64>,
    pub full_low_hours: Option<f64>,
    pub full_high_hours: Option<f64>,
    pub cycles: usize,
    pub endpoint: u8,
    pub to_full: Option<i32>,
    pub charging: bool,
    pub rate: Option<f64>,
    pub week_rate: Option<f64>,
    pub month_rate: Option<f64>,
    pub observed_hours: f64,
    pub runs: usize,
    pub updated: Option<i64>,
    pub confidence: u8,
    pub reason: &'static str,
}

// NUL cannot occur in an external key. Keep all series under the same
// retention and size limits, without changing the identity of old charts.
pub(super) fn owner(id: &str) -> &str {
    id.split_once('\0').map_or(id, |(key, _)| key)
}
pub(super) fn valid_series(id: &str) -> bool {
    id.split_once('\0').map_or_else(
        || valid_key(id),
        |(key, name)| valid_key(key) && valid_key(name),
    )
}
fn part_id(key: &str, part: &str) -> String {
    if part.is_empty() {
        key.to_owned()
    } else {
        format!("{key}\0{part}")
    }
}
fn usable(d: &Device, c: &Component) -> bool {
    c.level.is_empty() && unique_reading(d, c)
}
// A packet for another cell can leave the selected gauge entirely cached.
// An equal, freshly observed contributing cell is independent evidence.
pub(super) fn fresh_aggregate(d: &Device) -> bool {
    let Some(r) = &d.reception else { return true };
    if d.batteries.is_empty() {
        return !r.repeated("");
    }
    // DischargingBuds displays the case only while neither bud reports.
    // This fallback is for the chart, not for charge completion or runtime.
    let case_only = d.battery_summary == crate::BatterySummary::DischargingBuds
        && !d.batteries.iter().any(|c| d.contributes(c));
    d.batteries.iter().any(|c| {
        (d.contributes(c) || (case_only && c.name == "Case"))
            && usable(d, c)
            && c.percent == d.percent
            && c.charging == d.charging
            && !r.repeated(&c.name)
    })
}
fn unique_reading(d: &Device, c: &Component) -> bool {
    c.reporting()
        && valid_key(&c.name)
        && d.batteries
            .iter()
            .filter(|other| other.name == c.name)
            .count()
            == 1
}

// An unavailable gauge is weaker evidence than a device-reported sleep.
// Never grant it the day-long sleep allowance. Measure this budget from
// the last REAL reading, not from the latest retry or cached observation.
const MAX_GAUGE_SILENCE: i64 = 3 * 60;

fn interruption(d: &Device, part: &str) -> GapReason {
    if d.fresh_charge_only() || d.discharge_unconfirmed() || (!d.live() && d.charging) {
        GapReason::Charge
    } else if d.radio_silent {
        GapReason::RadioSilent
    } else if d.no_response || d.inventory_incomplete || d.poll_deferred {
        GapReason::Timeout
    } else if !d.connected {
        GapReason::Offline
    } else if d.asleep {
        GapReason::Sleeping
    } else if d.live() && !part.is_empty() {
        let mut entries = d.batteries.iter().filter(|c| c.name == part);
        if entries.next().is_some_and(|c| c.status == "sleeping") && entries.next().is_none() {
            GapReason::Sleeping
        } else {
            GapReason::MissingPart
        }
    } else if d.cached_at.is_some() || d.cached_property {
        GapReason::Cached
    } else {
        GapReason::Timeout
    }
}

impl History {
    pub(super) fn record_parts(
        &mut self,
        d: &Device,
        now: i64,
        study: Option<&crate::battery::Study>,
    ) -> bool {
        let mut changed = false;
        for c in d.batteries.iter().filter(|c| usable(d, c)) {
            if d.reception.as_ref().is_some_and(|r| r.repeated(&c.name)) {
                continue;
            }
            let cell = Device {
                percent: c.percent,
                charging: c.charging,
                full: c.full,
                full_signal: c.full_signal,
                inferred_full: c.inferred_full,
                ..Default::default()
            };
            let gauge = study
                .and_then(|s| s.gauge(&d.key, &c.name, now))
                .unwrap_or(c.percent);
            changed |= self.record_one(&part_id(&d.key, &c.name), &cell, now, gauge);
        }
        changed
    }

    pub(crate) fn replace_device(&mut self, key: &str, now: i64) -> bool {
        let mut changed = false;
        for (_, s) in self.series.iter_mut().filter(|(id, _)| owner(id) == key) {
            s.reset_cell(now);
            changed = true;
        }
        changed
    }

    pub(crate) fn forget_hints(&mut self, key: &str) {
        for (_, series) in self.series.iter_mut().filter(|(id, _)| owner(id) == key) {
            series.pause();
            series.model_start = series.model_start.max(series.last_seen().saturating_add(1));
            series.unresolved_curve = false;
            series.learned = Default::default();
            series.cycles = Default::default();
            series.habits = Some(Default::default());
            series.trend = Some(Default::default());
        }
    }

    pub(crate) fn interrupt_charge_rate(&mut self, key: &str) {
        for (_, s) in self.series.iter_mut().filter(|(id, _)| owner(id) == key) {
            s.charge_points.clear();
        }
    }

    // Removing a profile ends observation, not the battery's discharge cycle.
    // Flush a real unsaved endpoint without manufacturing a radio disconnect.
    pub(crate) fn pause_device(&mut self, key: &str) -> bool {
        self.pause_device_for(key, GapReason::Paused)
    }

    pub(crate) fn pause_device_for(&mut self, key: &str, reason: GapReason) -> bool {
        let mut changed = false;
        for (_, series) in self.series.iter_mut().filter(|(id, _)| owner(id) == key) {
            series.pause_for(reason);
            if let Some(t) = &mut series.trend {
                t.pause(false);
            }
            if let Some(h) = &mut series.habits {
                h.interrupt(false);
            }
            changed = true;
        }
        changed
    }

    pub(crate) fn pause_all(&mut self) -> bool {
        // Persist the reset even if all devices are already paused. An
        // explicit empty model also prevents replay after recording resumes.
        for s in self.series.values_mut() {
            s.pause();
            s.model_start = s.model_start.max(s.last_seen().saturating_add(1));
            s.learned = Default::default();
            s.unresolved_curve = false;
            s.cycles = Default::default();
            s.habits = Some(Default::default());
            s.trend = Some(Default::default());
        }
        !self.series.is_empty()
    }

    pub(crate) fn observe(&mut self, d: &Device, now: i64, study: &crate::battery::Study) -> bool {
        if d.replayed || !valid_key(&d.key) || !valid_time(now) {
            return false;
        }
        let mut changed = false;
        for (id, s) in self.series.iter_mut().filter(|(k, _)| owner(k) == d.key) {
            let part = id.split_once('\0').map_or("", |(_, p)| p);
            if now < s.last_reading() || now < s.model_start {
                continue;
            }
            // A fresh cable event may arrive without any new percentage.
            // Finish the old interval at its last real point, do not stitch
            // unplug/replug cycles or a different cell's charge to that rate.
            if d.live()
                && (d.status_only()
                    || d.reception.as_ref().is_some_and(|r| r.repeated(part))
                    || (part.is_empty() && !fresh_aggregate(d)))
            {
                let status = if part.is_empty() {
                    Some((charging_session(d), crate::alerts::fully_charged(d)))
                } else {
                    d.batteries
                        .iter()
                        .find(|c| c.name == part && usable(d, c))
                        .map(|c| (c.charging, c.full))
                };
                if let Some((on, full)) = status {
                    let active = s.sessions.back().is_some_and(|p| p.active);
                    // A completion flag can arrive after the last real gauge.
                    // Record the flag without extending the measured interval.
                    if full
                        && let Some(session) = s.sessions.back_mut()
                        && session.active
                        && !session.completed
                        && (0..=MAX_GAP).contains(&now.saturating_sub(session.end))
                    {
                        session.completed = true;
                        changed = true;
                    }
                    if on != active
                        && (active || !s.interrupted || s.pending_gap.is_some_and(GapReason::soft))
                    {
                        s.pause_for(GapReason::Charge);
                        s.break_measurement();
                        changed = true;
                    }
                    continue;
                }
            }
            if study.replaced(&d.key, part, now) {
                s.reset_cell(now);
                changed = true;
            }
            let valid = if part.is_empty() {
                d.level.is_empty()
            } else {
                d.batteries.iter().any(|c| c.name == part && usable(d, c))
            };
            let ordinal = if part.is_empty() {
                d.batteries.is_empty() && !d.level.is_empty()
            } else {
                d.batteries
                    .iter()
                    .any(|c| c.name == part && !c.level.is_empty() && unique_reading(d, c))
            };
            if d.live() && ordinal {
                continue;
            }
            if !d.asleep
                && !d.holding()
                && !d.radio_silent
                && !d.no_response
                && !d.inventory_incomplete
                && !d.poll_deferred
                && (!d.connected
                    || (!part.is_empty()
                        && d.batteries
                            .iter()
                            .any(|c| c.name == part && !c.online && c.status != "sleeping")))
            {
                changed |= s.cycles.disconnect(s.last_observed, now);
            }
            if !d.live() || !valid {
                let reason = interruption(d, part);
                if let Some(t) = &mut s.trend {
                    changed |= if reason.soft() && reason != GapReason::Sleeping {
                        t.suspend_gauge()
                    } else {
                        t.pause(reason == GapReason::Sleeping)
                    };
                }
                if let Some(h) = &mut s.habits {
                    changed |= h.interrupt(reason.soft());
                }
                if reason == GapReason::Charge {
                    s.cycles.break_trace();
                }
                changed |= s.pause_for(reason);
            } else if !s.interrupted && now.saturating_sub(s.last_reading()) > HOUR {
                // No explicit transition explains this hole. Equal endpoints
                // alone do not establish elapsed sleep. An existing pause has
                // its own evidence (including a confirmed offline endpoint).
                s.stop_discharge();
                changed |= s.pause_for(GapReason::LongGap);
            }
        }
        if !d.live() || d.status_only() {
            return changed;
        }
        let levels = std::iter::once(("", d.level.as_str(), d.charging))
            .filter(|_| d.batteries.is_empty())
            .chain(
                d.batteries
                    .iter()
                    .filter(|c| unique_reading(d, c))
                    .map(|c| (c.name.as_str(), c.level.as_str(), c.charging)),
            );
        for (name, level, charging) in levels.filter(|(_, l, _)| !l.is_empty()) {
            if d.reception.as_ref().is_some_and(|r| r.repeated(name)) {
                continue;
            }
            let s = self.series.entry(part_id(&d.key, name)).or_default();
            if now < s.last_reading() || now < s.model_start {
                continue;
            }
            if s.habits.is_some() || !s.cycles.empty() || (!s.interrupted && !s.samples.is_empty())
            {
                s.trend = None;
                s.habits = None;
                s.cycles = Default::default();
                s.model_start = now;
                s.pause_for(GapReason::Source);
                changed = true;
            }
            let t = s.trend.get_or_insert_default();
            if charging {
                changed |= t.pause(false);
            } else {
                changed |= t.ordinal(level, now);
            }
        }
        if self.series.len() > MAX_DEVICES {
            changed |= self.trim(now);
        }
        // A change of measurement source is not energy consumed or restored.
        let parts = d
            .batteries
            .iter()
            .filter(|c| usable(d, c) && study.rebased(&d.key, &c.name, now));
        let mut aggregate = study.rebased(&d.key, "", now);
        for c in parts {
            aggregate = true;
            if let Some(s) = self.series.get_mut(&part_id(&d.key, &c.name)) {
                s.change_source();
                changed = true;
            }
        }
        if aggregate && let Some(s) = self.series.get_mut(&d.key) {
            s.change_source();
            changed = true;
        }
        // Mark the conflict before feeding this frame. Preserve chart readings,
        // but never train on the disputed interval, including its first point.
        for (name, charging) in std::iter::once(("", d.charging)).chain(
            d.batteries
                .iter()
                .filter(|c| usable(d, c))
                .map(|c| (c.name.as_str(), c.charging)),
        ) {
            let disputed = study.unresolved_curve(&d.key, name);
            let id = part_id(&d.key, name);
            if !disputed && !self.series.contains_key(&id) {
                continue;
            }
            let s = self.series.entry(id).or_default();
            let unresolved = disputed || (charging && s.unresolved_curve);
            if s.unresolved_curve != unresolved {
                s.change_source();
                s.model_start = now;
                // Do not reconstruct the disputed segment from the chart later.
                s.trend.get_or_insert_default();
                s.habits.get_or_insert_default();
                s.unresolved_curve = unresolved;
                changed = true;
            }
        }
        changed |= if d.level.is_empty() {
            // A voltage correction alone is not evidence of a battery swap.
            self.record_gauge(
                d,
                now,
                study.gauge(&d.key, "", now).unwrap_or(d.percent),
                Some(study),
            )
        } else {
            self.record_parts(d, now, Some(study))
        };
        for name in std::iter::once("").chain(d.batteries.iter().map(|c| c.name.as_str())) {
            if let Some(s) = self.series.get_mut(&part_id(&d.key, name)) {
                s.learned = study.runtime_hint(&d.key, name);
            }
        }
        changed
    }

    pub fn part_forecast(&self, d: &Device, part: &str, now: i64) -> Forecast {
        let mut f = Forecast {
            part: part.into(),
            reason: "samples",
            ..Default::default()
        };
        if !d.live() || d.replayed || d.holding() {
            f.reason = "offline";
            return f;
        }
        if d.discharge_unconfirmed() {
            f.reason = if d.system_power == Some(crate::windows_devices::host::Supply::External) {
                "externalPower"
            } else {
                "unknownPower"
            };
            return f;
        }
        let series = self.series.get(&part_id(&d.key, part));
        if let Some(t) = series.and_then(|s| s.trend.as_ref())
            && t.is_ordinal()
        {
            f.trend = Some(t.report(now, 0, false));
            f.updated = t.ordinal_at();
        }
        let (pct, charging, full) = if part.is_empty() {
            if !d.level.is_empty() || !d.batteries.is_empty() {
                f.reason = "scale";
                return f;
            }
            (d.percent, d.charging, crate::alerts::fully_charged(d))
        } else {
            let Some(cell) = d.batteries.iter().find(|c| c.name == part && c.reporting()) else {
                f.trend = None;
                f.updated = None;
                f.reason = "offline";
                return f;
            };
            if !usable(d, cell) {
                if !unique_reading(d, cell) {
                    f.trend = None;
                    f.updated = None;
                }
                f.reason = "scale";
                return f;
            }
            (cell.percent, cell.charging, cell.full)
        };
        f.charging = charging;
        let allow =
            series.is_some_and(|s| !s.interrupted && !s.unresolved_curve) && !charging && !full;
        // A status update or another cell's packet cannot refresh this
        // gauge's prediction. Keep the historical diagnostics available.
        let fresh = !d.status_only()
            && !d.poll_deferred
            && !d.inventory_incomplete
            && !d.reception.as_ref().is_some_and(|r| r.repeated(part));
        f.trend = series
            .and_then(|s| s.trend.as_ref())
            .map(|t| t.report(now, pct, allow && fresh));
        let verified = f.trend.as_ref().is_some_and(|t| t.projection.is_some());
        let drift = f.trend.as_ref().is_some_and(|t| t.stage == "changed");
        if let Some(s) = series
            && let Some(h) = &s.habits
        {
            f.learning = Some(h.stats(now, pct, allow && fresh && !drift, verified));
            f.updated = s.last_observed.map(|p| p.time);
        }
        if full {
            f.to_full = Some(0);
            f.reason = "full";
            return f;
        }
        if let Some(s) = series {
            s.estimate(&mut f, now, pct, charging);
            if !fresh {
                // An independent part may still have a valid forecast, but
                // a replay must not keep this part's deadline alive.
                f.hours = None;
                f.low_hours = None;
                f.high_hours = None;
                f.to_full = None;
                f.confidence = 0;
                f.reason = "gap";
            } else if drift && allow {
                f.reason = "changed";
            }
            s.cycles.qualify(&mut f, pct, now);
            s.cycles.review(&mut f, now);
            // Short-range battery milestones have their own endpoint. Never
            // feed them back to the lifetime or recharge validators.
            if allow
                && f.hours.is_none()
                && f.full_hours.is_none()
                && f.reason == "samples"
                && !f.runtime_checks.withheld
                && fresh
                && !f.learning.as_ref().is_some_and(|l| l.next.is_some())
            {
                f.recent = recent::measure(s, pct, now);
            }
            // Keep retrospective diagnostics but withhold all extrapolations.
            if s.unresolved_curve {
                f.rate = None;
                f.hours = None;
                f.low_hours = None;
                f.high_hours = None;
                f.full_hours = None;
                f.full_low_hours = None;
                f.full_high_hours = None;
                f.to_full = None;
                f.endpoint = 0;
                f.confidence = 0;
                f.reason = "samples";
                if let Some(l) = &mut f.learning {
                    l.next = None;
                }
            }
            if (f.reason == "changed" || f.reason == "gap")
                && let Some(t) = &mut f.trend
            {
                t.projection = None;
                t.stage = if f.reason == "changed" {
                    "changed"
                } else {
                    "collect"
                };
            }
            if (f.reason == "changed" || f.reason == "gap")
                && let Some(l) = &mut f.learning
            {
                l.next = None;
            }
        }
        // Explain only the final decision. Private candidates used for model
        // validation and non-numeric or offline readings have no guidance.
        f.guidance = Some(Guidance::from_result(&f, series, pct, now));
        f
    }

    pub fn forecast(&self, d: &Device, now: i64) -> Forecast {
        if d.batteries.is_empty() {
            return self.part_forecast(d, "", now);
        }
        // A minimum percentage may come from a different cell to the shortest
        // remaining time. Never run the predictor on a switching minimum.
        let included = |c: &&Component| d.contributes(c);
        let mut online = d.batteries.iter().filter(included).peekable();
        if d.live()
            && !d.replayed
            && !d.holding()
            && online.peek().is_some()
            && online.all(|c| c.full && usable(d, c))
        {
            return Forecast {
                reason: "full",
                to_full: Some(0),
                ..Default::default()
            };
        }
        let eligible = |c: &&Component| included(c) && !c.full;
        let charging = d.batteries.iter().filter(eligible).all(|c| c.charging);
        let multiple = d
            .batteries
            .iter()
            .filter(eligible)
            .filter(|c| c.charging == charging)
            .nth(1)
            .is_some();
        let mut result: Option<Forecast> = None;
        for c in d
            .batteries
            .iter()
            .filter(eligible)
            .filter(|c| c.charging == charging)
        {
            if !usable(d, c) {
                return Forecast {
                    reason: "scale",
                    ..Default::default()
                };
            }
            let mut value = self.part_forecast(d, &c.name, now);
            // A voluntary charge of one component is not a device-wide event.
            // Keep historical stats but only invite training per component.
            if multiple {
                value.recent = None;
                value.trend = None;
                if let Some(l) = &mut value.learning {
                    l.next = None;
                    l.part_only = true;
                }
            }
            // Missing evidence for one active part cannot establish the
            // shortest runtime (or the time until all cells finish charging).
            if value.hours.is_none() && value.to_full.is_none() {
                return value;
            }
            if result.as_ref().is_none_or(|r| {
                if charging {
                    value.to_full > r.to_full
                } else {
                    value.hours < r.hours
                }
            }) {
                result = Some(value);
            }
        }
        result.unwrap_or(Forecast {
            reason: "offline",
            ..Default::default()
        })
    }
}
#[derive(Clone, Copy)]
struct Run {
    rate: f64,
    hours: f64,
    end: i64,
}
// Long-baseline median slopes resist a transient high or low endpoint.
// Bound the work for month-long traces. Keep flat and rising pairs in the
// distribution: discarding them would systematically overstate discharge.
fn slopes(samples: &[Point]) -> Vec<f64> {
    let n = samples.len().min(32);
    if n < 2 {
        return Vec::new();
    }
    let point = |i: usize| samples[i * (samples.len() - 1) / (n - 1)];
    let span = point(n - 1).time - point(0).time;
    let mut result = Vec::new();
    for i in 0..n - 1 {
        let a = point(i);
        for j in i + 1..n {
            let b = point(j);
            if (b.time - a.time) * 3 >= span && b.time > a.time {
                result.push(
                    f64::from(a.percent - b.percent) * HOUR as f64 / (b.time - a.time) as f64,
                );
            }
        }
    }
    result
}

fn run(samples: &[Point]) -> Option<Run> {
    let (first, last) = (samples.first()?, samples.last()?);
    let hours = (last.time - first.time) as f64 / HOUR as f64;
    let drop = first.percent - last.percent;
    if samples.len() < 4 || hours < 0.5 || (hours < 2. && drop < 9) || drop < 3 || first.charging {
        return None;
    }
    // A single step (including a recalibration) is not a measured slope.
    let drops = samples.windows(2).map(|p| p[0].percent - p[1].percent);
    if drops.clone().filter(|n| *n > 0).count() < 2 || drops.max().unwrap_or(0) * 4 > drop * 3 {
        return None;
    }
    // A long plateau with just a couple of large gauge corrections is not
    // a continuous discharge trend, even when its endpoint drop is large.
    if samples.len() >= 7 && !distributed_drop(samples, 3) {
        return None;
    }
    let rate = if samples.len() >= 7 {
        median(&mut slopes(samples))?
    } else {
        f64::from(drop) / hours
    };
    (0.02..=100.).contains(&rate).then_some(Run {
        rate,
        hours,
        end: last.time,
    })
}
// Count new lows, not repeated oscillations around the same gauge tick.
// Reject traces in which one correction accounts for most of the net loss.
fn distributed_drop(points: &[Point], required: usize) -> bool {
    let mut low = points[0].percent;
    let mut steps = 0;
    let mut largest = 0;
    for p in &points[1..] {
        if p.percent < low {
            largest = largest.max(low - p.percent);
            low = p.percent;
            steps += 1;
        }
    }
    steps >= required && largest * 2 <= points[0].percent - points.last().unwrap().percent
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some((values[(values.len() - 1) / 2] + values[mid]) / 2.)
}
fn broken(a: &Point, b: &Point) -> bool {
    a.charging
        || b.charging
        || b.gap
        || !(1..=MAX_GAP).contains(&(b.time - a.time))
        || !(-25..=1).contains(&(b.percent - a.percent))
}
// A frequently sleeping device may never sustain one two-hour run.
// Pool measured awake intervals from the current discharge only. Neither
// elapsed sleep nor a change first observed on waking counts as consumption.
fn awake_periods(points: &[Point], current: &[Point]) -> Option<(Run, usize)> {
    let last = current.last()?;
    if last.time - current.first()?.time < 600 {
        return None;
    }
    let mut seconds = 0;
    let mut drop = 0;
    let mut changes = 0;
    let mut largest = 0;
    let mut count = 0;
    let mut measured = false;
    for pair in points.windows(2).rev() {
        let (a, b) = (pair[0], pair[1]);
        let delta = a.percent - b.percent;
        if a.charging
            || b.charging
            || last.time - a.time > 7 * DAY
            || !(1..=MAX_GAP).contains(&(b.time - a.time))
            || !(-1..=25).contains(&delta)
        {
            break;
        }
        if b.gap {
            // A guide line or an equal percentage in a legacy file cannot
            // establish that these were parts of the same discharge cycle.
            if delta != 0
                || !b.gap_reason.is_some_and(|reason| {
                    reason == GapReason::Sleeping
                        || (reason.soft() && b.time - a.time <= MAX_GAUGE_SILENCE)
                })
            {
                break;
            }
            measured = false;
            continue;
        }
        if !measured {
            count += 1;
            measured = true;
        }
        seconds += b.time - a.time;
        drop += delta;
        changes += i32::from(delta > 0);
        largest = largest.max(delta);
        if seconds >= 6 * HOUR {
            break;
        }
    }
    if count < 3 || seconds < 2 * HOUR || drop < 3 || changes < 3 || largest * 2 > drop {
        return None;
    }
    let hours = seconds as f64 / HOUR as f64;
    let rate = f64::from(drop) / hours;
    let since = last.time - current[0].time;
    let recent_drop = f64::from(current[0].percent - last.percent);
    let expected = rate * since as f64 / HOUR as f64;
    if (recent_drop - expected).abs() > 2.0 || !(0.02..=100.).contains(&rate) {
        return None;
    }
    Some((
        Run {
            rate,
            hours,
            end: last.time,
        },
        count,
    ))
}

impl Series {
    fn reset_cell(&mut self, now: i64) {
        self.pause_for(GapReason::Replacement);
        self.model_start = now;
        self.awaiting_sample = true;
        self.unresolved_curve = false;
        self.cycles = Default::default();
        self.trend = Some(Default::default());
        self.habits = Some(Default::default());
        self.learned = Default::default();
    }

    // Use the same forecast as an online device, before its outcome exists.
    // A suppressed estimate can still be tested privately on the next cycle.
    pub(super) fn freeze_runtime(&mut self, now: i64, pct: i32) {
        if self.unresolved_curve {
            return;
        }
        let Some(slot) = self.cycles.checkpoint(pct, now) else {
            return;
        };
        if self
            .trend
            .as_ref()
            .is_some_and(|t| t.report(now, pct, true).stage == "changed")
        {
            return;
        }
        let mut f = Forecast::default();
        self.estimate(&mut f, now, pct, false);
        self.cycles.qualify(&mut f, pct, now);
        self.cycles.freeze(slot, &f, now);
    }

    fn change_source(&mut self) {
        self.break_measurement();
        if let Some(t) = &mut self.trend {
            t.new_source();
        }
        self.learned = Default::default();
    }

    pub(super) fn break_measurement(&mut self) {
        self.mark_gap(GapReason::Source);
        self.stop_discharge();
        self.charge_points.clear();
        self.interrupted = true;
    }

    fn stop_discharge(&mut self) {
        if let Some(t) = &mut self.trend {
            t.pause(false);
        }
        if let Some(h) = &mut self.habits {
            h.interrupt(false);
        }
        self.cycles.break_trace();
    }

    // Allow a brief, unchanged reading to resume the prior discharge model,
    // not to act as a new drop. Both models exclude this pause from online
    // time. Chart samples remain separated even when an anchor is retained.
    pub(super) fn resolve_silence(&mut self, d: &Device, now: i64) {
        if self.interrupted && self.last_observed.is_none() && !d.charging {
            // A charging report after a real disconnect may still confirm
            // its endpoint. A return to ordinary use is a different event.
            self.cycles.resume_discharge(d.percent);
        }
        let Some((at, pct, uncertain)) = self.trend.as_ref().and_then(trend::Trend::paused_gauge)
        else {
            return;
        };
        let limit = if uncertain { MAX_GAUGE_SILENCE } else { DAY };
        if d.charging || d.full || d.inferred_full || d.discharge_unconfirmed() {
            self.mark_gap(GapReason::Charge);
            self.stop_discharge();
        } else if pct != d.percent || !(0..=limit).contains(&now.saturating_sub(at)) {
            self.stop_discharge();
        }
    }

    pub(super) fn pause(&mut self) -> bool {
        self.pause_for(GapReason::Paused)
    }

    pub(super) fn pause_for(&mut self, reason: GapReason) -> bool {
        let marked = self.mark_gap(reason);
        if let (Some(last), Some(p)) = (self.samples.back(), self.last_observed.take())
            && !p.charging
            && !last.charging
            && !self.interrupted
            && p.time - last.time >= 300
        {
            self.samples.push_back(p);
        }
        self.charge_points.clear();
        let ended = self
            .sessions
            .back_mut()
            .is_some_and(|s| std::mem::take(&mut s.active));
        !std::mem::replace(&mut self.interrupted, true) || ended || marked
    }
    fn estimate(&self, f: &mut Forecast, now: i64, pct: i32, charging: bool) {
        let mut points: Vec<_> = self
            .samples
            .iter()
            .copied()
            .filter(|p| {
                (now.saturating_sub(RETENTION).max(self.model_start)..=now).contains(&p.time)
            })
            .collect();
        // Use an actual new reading between chart writes, never the wall clock.
        if let (Some(actual), Some(p)) = (self.last_observed, points.last())
            && !charging
            && !p.charging
            && !self.interrupted
            && !actual.charging
            && actual.time <= now
            && actual.time - p.time >= 60
            && actual.percent == pct
            && pct != p.percent
        {
            points.push(actual);
        }
        let Some(last) = points.last() else { return };
        f.updated = Some(self.last_observed.map_or(last.time, |p| p.time));
        let mut runs = Vec::new();
        let mut weekly = Vec::new();
        let mut current = &[][..];
        for segment in points.chunk_by(|a, b| !broken(a, b)) {
            current = segment;
            if let Some(r) = run(segment) {
                runs.push(r);
                let start = segment.partition_point(|p| p.time < now - 7 * DAY);
                if let Some(week) = run(&segment[start..]) {
                    weekly.push(week.rate);
                }
            }
        }
        f.observed_hours = runs.iter().map(|r| r.hours).sum();
        f.runs = runs.len();
        f.month_rate = median(&mut runs.iter().map(|r| r.rate).collect::<Vec<_>>());
        f.week_rate = median(&mut weekly);
        if self.interrupted || now < self.last_seen() {
            f.reason = "gap";
            return;
        }
        if charging {
            if self.current_charge(now, pct).is_some() {
                f.to_full = self.minutes_to_full(now).filter(|m| *m > 0);
            }
            f.reason = if f.to_full.is_some() {
                "charging"
            } else {
                "samples"
            };
            if f.to_full.is_some() {
                f.confidence = 1;
            }
            return;
        }
        if now - last.time > MAX_AGE || last.charging || !(-25..=1).contains(&(pct - last.percent))
        {
            f.reason = "gap";
            return;
        }
        let Some(session) = run(current) else {
            // Do not double-count complete sessions in the short-period fallback.
            let since = runs
                .last()
                .map_or(0, |r| points.partition_point(|p| p.time <= r.end));
            if let Some((pooled, count)) = awake_periods(&points[since..], current) {
                let hours = f64::from(pct) / pooled.rate;
                if pct > 0 && hours.is_finite() {
                    f.observed_hours += pooled.hours;
                    f.runs += count;
                    f.hours = Some(hours);
                    f.rate = Some(pooled.rate);
                    f.reason = "awake";
                    f.confidence = 1;
                }
            }
            return;
        };
        // Prefer a measured recent slope over an average across old workloads.
        // No trailing window may bridge a charge, an interruption or a reset.
        let short = &current[current.partition_point(|p| p.time < last.time - 3 * HOUR)..];
        let recent = run(short);
        let (learned, step) = self.learned;
        let coarse = step.unwrap_or(1).max(1) as f64;
        let flat_hours = current
            .iter()
            .rev()
            .take_while(|p| p.percent == pct)
            .last()
            .map_or(0., |p| (last.time - p.time) as f64 / HOUR as f64);
        if flat_hours * session.rate > 3. * coarse && flat_hours >= 2. {
            // A prolonged plateau contradicts the observed rate. No countdown.
            return;
        }
        let mut rate = session.rate;
        let mut reason = "session";
        if let Some(r) = recent
            && r.hours < session.hours
        {
            let ratio = r.rate / session.rate;
            if !(0.7..=1.4).contains(&ratio) {
                rate = r.rate;
                reason = "changed";
            } else {
                let weight = (r.hours / session.hours).sqrt();
                rate = weight * r.rate + (1. - weight) * session.rate;
            }
        }
        let fast = &current[current.partition_point(|p| p.time < last.time - HOUR)..];
        if let Some(r) = run(fast)
            && !(2.0 / 3.0..=1.5).contains(&(r.rate / rate))
        {
            rate = r.rate;
            reason = "changed";
        }
        let mut evidence = Vec::new();
        // A learned rate can corroborate but cannot supply a missing session.
        if let Some(sec) = learned.filter(|s| *s > 0) {
            evidence.push(3600. / sec as f64);
        }
        let mut references: Vec<_> = runs.iter().filter(|r| r.end < last.time).collect();
        references.sort_by_key(|r| r.end);
        for r in references.iter().rev().take(12) {
            evidence.push(r.rate);
        }
        // Independent, non-overlapping intervals within a long discharge.
        let mut end = current.len();
        while end >= 4 {
            let start =
                current[..end].partition_point(|p| p.time < current[end - 1].time - 3 * HOUR);
            if let Some(window) = run(&current[start..end]) {
                evidence.push(window.rate);
            }
            if start == 0 || start + 1 >= end {
                break;
            }
            end = start + 1;
        }
        let drop = (current[0].percent - last.percent) as f64;
        let agree = evidence
            .iter()
            .filter(|&&r| (0.8..=1.25).contains(&(r / rate)))
            .count();
        if reason != "changed" {
            // Blend only compatible prior observations. More observed drop
            // reduces dependence on historical baselines and coarse steps.
            let mut sum = rate * (drop / coarse).max(1.);
            let mut weight = (drop / coarse).max(1.);
            for r in references.iter().rev().take(12) {
                if (0.8..=1.25).contains(&(r.rate / rate)) {
                    let w = (r.hours / session.hours).min(1.)
                        / (1. + (now - r.end) as f64 / (7 * DAY) as f64);
                    sum += w * r.rate;
                    weight += w;
                }
            }
            rate = sum / weight;
        }
        let hours = f64::from(pct) / rate;
        if pct == 0 || !hours.is_finite() {
            return;
        }
        f.confidence = if agree >= 3
            && agree * 4 >= evidence.len() * 3
            && drop >= coarse * 2.
            && reason != "changed"
        {
            2
        } else {
            1
        };
        f.rate = Some(rate);
        f.hours = Some(hours);
        f.reason = reason;
        // A sparse gauge can take hours to move one tick. Use the middle
        // half of measured slopes instead of reporting a precise single ETA.
        if reason == "session" && drop <= 6. * coarse && current.len() >= 7 {
            let mut measured = slopes(current);
            measured.sort_unstable_by(f64::total_cmp);
            let slow = measured[measured.len() / 4];
            let fast = measured[measured.len() * 3 / 4];
            if slow > 0. && fast > slow * 1.20 {
                f.confidence = 1;
                f.low_hours = Some(f64::from(pct) / fast.max(rate));
                f.high_hours = Some(f64::from(pct) / slow.min(rate));
                return;
            }
        }
        if f.confidence == 1 && evidence.len() >= 2 && reason != "changed" {
            // An empirical range, never a made-up +/- error band.
            let mut rates: Vec<_> = evidence
                .into_iter()
                .filter(|r| (0.5..=2.).contains(&(r / rate)))
                .collect();
            if rates.len() >= 2 {
                rates.push(rate);
                rates.sort_unstable_by(f64::total_cmp);
                let lo = f64::from(pct) / rates[rates.len() - 1];
                let hi = f64::from(pct) / rates[0];
                if hi - lo >= 0.25 {
                    f.low_hours = Some(lo);
                    f.high_hours = Some(hi);
                }
            }
        }
    }
}
