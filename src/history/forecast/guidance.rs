//! Read-only explanations for runtime metrics. One device can have a usable
//! estimate for its current charge and no full-discharge history, or vice versa.
use super::*;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Guidance {
    pub state: &'static str,
    pub cycle_state: &'static str,
    pub cycles_required: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charge: Option<ChargeProgress>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeProgress {
    pub points: usize,
    pub minutes: i64,
    pub rise: i32,
    pub min_points: usize,
    pub min_minutes: i64,
    pub min_rise: i32,
}

impl ChargeProgress {
    fn current(series: Option<&Series>, pct: i32, now: i64) -> Self {
        // ChargeHistory can span a rate reset. Use only the very same
        // distinct readings and time window as minutes_to_full.
        let mut progress = Self {
            points: 0,
            minutes: 0,
            rise: 0,
            min_points: MIN_CHARGE_POINTS,
            min_minutes: MIN_CHARGE_MINUTES,
            min_rise: MIN_CHARGE_RISE,
        };
        if let Some(s) = series
            && let Some(session) = s.current_charge(now, pct)
            && let Some(&(time, level)) = s.charge_points.front()
        {
            progress.points = s.charge_points.len();
            progress.minutes = session.end.saturating_sub(time).max(0) / 60;
            progress.rise = session.to.saturating_sub(level).max(0);
        }
        progress
    }
}

impl Guidance {
    pub(super) fn from_result(f: &Forecast, series: Option<&Series>, pct: i32, now: i64) -> Self {
        let cycles_required = series.and_then(|s| s.cycles.required(now));
        let cycle_state = if series.is_some_and(|s| s.unresolved_curve) {
            "curve"
        } else if f.runtime_checks.withheld {
            "backtest"
        } else if f.full_hours.is_some() {
            "ready"
        } else if cycles_required.is_some_and(|n| f.cycles >= n) {
            "inconsistent"
        } else {
            "cycles"
        };
        let mut charge = None;
        let state = if cycle_state == "curve" {
            "curve"
        } else if f.hours.is_some() || f.to_full.is_some() {
            "ready"
        } else if f.charging && pct == 100 {
            "fullSignal"
        } else if f.charging
            && series
                .and_then(|s| s.charge_points.back())
                .is_some_and(|(at, _)| {
                    !(0..=MAX_CHARGE_POINT_AGE).contains(&now.saturating_sub(*at))
                })
        {
            "gap"
        } else if f.charging && f.reason != "gap" {
            let c = ChargeProgress::current(series, pct, now);
            let waiting =
                c.points < c.min_points || c.minutes < c.min_minutes || c.rise < c.min_rise;
            charge = Some(c);
            if waiting { "charging" } else { "chargeRate" }
        } else if cycle_state == "backtest" && !f.charging {
            "backtest"
        } else if matches!(f.reason, "gap" | "changed") {
            f.reason
        } else if cycle_state == "ready" {
            "discharge"
        } else {
            cycle_state
        };
        Self {
            state,
            cycle_state,
            cycles_required,
            charge,
        }
    }
}
