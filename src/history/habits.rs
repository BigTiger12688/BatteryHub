//! Learn time to a voluntary recharge independently of time to depletion.
//! A trace is one battery, never a rolling minimum of multiple batteries.
use super::*;
#[cfg(test)]
mod tests;

const KEEP: usize = 10;
const TRAIN: usize = 3;
const CHECKS: usize = 3;
const RECENT_CHECKS: usize = 2;
const FINE_DEPTH: i32 = 50;
const FINE_CHARGES: usize = 2 + RECENT_CHECKS;
const MIN_CURRENT_STEPS: u8 = 3;
const MIN_CURRENT_DROP: i32 = 6;
const WINDOW: i64 = MODEL_WINDOW;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Habits {
    recent: VecDeque<Episode>,
    // A new charge with an unknown starting point temporarily suspends
    // habit predictions until another forecast has been checked.
    blocked: bool,
    // Observed partial segments also count towards learning progress, but
    // never vote on a charge threshold or count as a validation event.
    fragments: VecDeque<Episode>,
    current: Option<Trace>,
    pending: Option<(i64, i32, Episode)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Episode {
    top: i32,
    low: i32,
    steps: u8,
    largest: i32,
    // Calendar seconds between successive new lows. Bins never include
    // unobserved percentages above top or below low.
    bands: [u32; 10],
    online: u32,
    tail: u32,
    end: i64,
    score: Option<(i32, bool)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Trace {
    data: Episode,
    last: i64,
    sleeping: bool,
    // Predictions frozen at two distinct discharge depths, before the
    // actual recharge time or level can be known.
    checks: [Option<(i64, u32, u32)>; 2],
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Learning {
    pub part_only: bool,
    pub charges: usize,
    pub required_charges: usize,
    pub required_tests: usize,
    pub charge_drop: i32,
    pub required_drop: i32,
    pub current_steps: u8,
    pub current_drop: i32,
    pub min_current_steps: u8,
    pub min_current_drop: Option<i32>,
    pub recent_tests: usize,
    pub required_recent_tests: usize,
    pub validation_failed: bool,
    pub target: Option<i32>,
    pub points: i32,
    pub online_hours: f64,
    pub elapsed_hours: f64,
    pub bands: Vec<(i32, i32, f64)>,
    pub tests: usize,
    pub error: Option<f64>,
    pub bias: Option<f64>,
    pub coverage: Option<f64>,
    pub next: Option<(f64, f64)>,
}

pub(super) fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_unstable_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.
}

fn overlap(lo: i32, hi: i32, i: usize) -> i32 {
    let base = i as i32 * 10;
    (hi.min(base + 10) - lo.max(base)).max(0)
}

impl Episode {
    fn drop(&self) -> i32 {
        self.top - self.low
    }
    // Keep enough room for two more gauge ticks before the learned recharge
    // threshold. A large jump can make further training on this trace futile.
    fn min_current_drop(&self, cutoff: i32) -> Option<i32> {
        let minimum = MIN_CURRENT_DROP.max(self.largest * 3);
        let steps_left = i32::from(MIN_CURRENT_STEPS.saturating_sub(self.steps));
        let needed = (minimum - self.drop()).max(steps_left);
        (self.low - cutoff >= self.largest.max(3) * 2 + needed).then_some(minimum)
    }
    fn seconds(&self) -> u32 {
        self.bands.iter().sum::<u32>() + self.tail
    }
    fn valid(&self) -> bool {
        (0..=100).contains(&self.top)
            && (0..=self.top).contains(&self.low)
            && (0..=100).contains(&self.largest)
            && self.bands.iter().map(|&s| i64::from(s)).sum::<i64>() + i64::from(self.tail)
                <= WINDOW
            && self.online <= self.seconds()
            && valid_time(self.end)
    }
    fn reliable(&self) -> bool {
        self.steps >= 6
            && self.drop() >= 12
            && self.largest * 4 <= self.drop()
            && self.seconds() >= 1800
            && self.online >= 900
            && self.tail * 4 <= self.seconds()
    }
    // Integrate only the observed portion of each band. No extension
    // down to zero or across a missing band.
    fn between(&self, lo: i32, hi: i32) -> Option<f64> {
        if hi > self.top || lo < self.low || lo >= hi {
            return None;
        }
        integrate(&self.bands, self.low, self.top, lo, hi)
    }
}

impl Trace {
    fn start(pct: i32, now: i64) -> Self {
        Self {
            last: now,
            data: Episode {
                top: pct,
                low: pct,
                end: now,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    fn push(&mut self, pct: i32, now: i64) -> bool {
        let e = &mut self.data;
        let dt = now.saturating_sub(self.last);
        if !(0..=DAY).contains(&dt)
            // Equal endpoints across a long silence do not prove sleep.
            || (!self.sleeping && dt > MAX_GAP)
            || (!self.sleeping && dt > HOUR && pct != e.low)
            || (self.sleeping && (e.low - pct).abs() > 1)
            || pct > e.low + 2
            || dt + i64::from(e.seconds()) > WINDOW
        {
            return false;
        }
        if !self.sleeping && dt <= HOUR {
            e.online += dt as u32;
        }
        self.sleeping = false;
        self.last = now;
        e.tail += dt as u32;
        let diff = e.low - pct;
        if diff > 0 {
            if e.tail == 0 {
                return false;
            }
            add_drop(&mut e.bands, e.low, pct, e.tail);
            e.tail = 0;
            e.end = now;
            e.largest = e.largest.max(diff);
            e.steps = e.steps.saturating_add(1);
            e.low = pct;
        }
        true
    }
    fn finish(mut self, now: i64) -> Option<Episode> {
        if self.sleeping || !(0..=1800).contains(&now.saturating_sub(self.last)) {
            return None;
        }
        let e = &mut self.data;
        e.tail += (now - self.last) as u32;
        e.end = now;
        if !e.valid() || !e.reliable() {
            return None;
        }
        let mut worst = 0i32;
        let mut covered = true;
        for (time, lo, hi) in self.checks.into_iter().flatten() {
            let actual = now.saturating_sub(time);
            if actual <= 0 {
                continue;
            }
            let error = (((f64::from(lo) + f64::from(hi)) / 2. / actual as f64 - 1.) * 100.)
                .round()
                .clamp(-100., 999.) as i32;
            if error.abs() > worst.abs() {
                worst = error;
            }
            covered &= (i64::from(lo)..=i64::from(hi)).contains(&actual);
            e.score = Some((worst, covered));
        }
        Some(self.data)
    }
}

// A one-point gauge can provide a repeatable discharge profile in less
// than a fortnight. Check each shared band: identical overall durations can
// hide opposite workloads at the top and bottom of the gauge.
fn consistent_fine_history(history: &VecDeque<Episode>) -> bool {
    if history.len() < 2 {
        return false;
    }
    let first = &history[0];
    history.iter().all(|e| {
        e.low > 0
            && e.drop() >= FINE_DEPTH
            && e.largest == 1
            && i32::from(e.steps) == e.drop()
            && e.top.abs_diff(first.top) <= 1
            && e.low.abs_diff(first.low) <= 1
            && e.online * 10 >= e.seconds() * 9
            && e.tail * 20 <= e.seconds()
            && e.seconds().abs_diff(first.seconds()) * 20 <= first.seconds()
            && e.score
                .is_none_or(|(error, hit)| hit && (-10..=10).contains(&error))
            && e.bands.iter().enumerate().all(|(i, &seconds)| {
                let n = overlap(e.low, e.top, i);
                let reference = overlap(first.low, first.top, i);
                n == 0
                    || reference == 0
                    || (0.9..=1.1).contains(
                        &(f64::from(seconds) * f64::from(reference)
                            / (f64::from(first.bands[i]) * f64::from(n))),
                    )
            })
    })
}

// A pair can seed a shadow prediction. It cannot publish an ETA.
fn training_size(history: &VecDeque<Episode>) -> usize {
    if history.len() != 2 {
        return TRAIN;
    }
    let slow = history
        .iter()
        .all(|e| e.steps >= 25 && e.drop() >= 50 && i64::from(e.seconds()) >= 14 * DAY)
        && (history[0].low - history[1].low).abs() <= 2
        && (0.9..=1.1)
            .contains(&(f64::from(history[0].seconds()) / f64::from(history[1].seconds())));
    if slow || consistent_fine_history(history) {
        2
    } else {
        TRAIN
    }
}

fn target(history: &VecDeque<Episode>) -> Option<i32> {
    if history.len() < training_size(history) {
        return None;
    }
    let threshold = middle(history.iter().map(|e| f64::from(e.low)).collect()).round() as i32;
    let depth = middle(history.iter().map(|e| f64::from(e.drop())).collect());
    let spread = middle(
        history
            .iter()
            .map(|e| f64::from(e.drop()) / f64::from(e.steps))
            .collect(),
    );
    let tolerance = (depth * 0.12).max(spread).min(10.);
    (threshold > 0
        && history
            .iter()
            .all(|e| f64::from((e.low - threshold).abs()) <= tolerance))
    .then_some(threshold)
}

// The same candidate is used for shadow testing and for display. Reject
// a workload change even when the battery has plenty of older history.
fn candidate(history: &VecDeque<Episode>, t: &Trace) -> Option<(u32, u32)> {
    let e = &t.data;
    let cutoff = target(history)?;
    if t.sleeping || e.steps < MIN_CURRENT_STEPS || e.drop() < e.min_current_drop(cutoff)? {
        return None;
    }
    let mut remaining = Vec::new();
    let mut observed = Vec::new();
    let mut recent = Vec::new();
    // Compare at least two ticks of a coarser gauge.
    let width = e.drop().min(10.max(2 * e.largest));
    for old in history {
        if let (Some(left), Some(past), Some(last)) = (
            old.between(old.low, e.low),
            old.between(e.low, e.top),
            old.between(e.low, e.low + width),
        ) {
            remaining.push(left + f64::from(old.tail));
            observed.push(past);
            recent.push(last);
        }
    }
    if remaining.len() < training_size(history) || remaining.len() * 4 < history.len() * 3 {
        return None;
    }
    // Reject an unrepresentative mix of awake and sleeping time.
    let reference = middle(
        history
            .iter()
            .map(|old| f64::from(old.online) / f64::from(old.seconds()))
            .collect(),
    );
    if (f64::from(e.online) / f64::from(e.seconds()) - reference).abs() > 0.25 {
        return None;
    }
    let past = middle(observed);
    let last = middle(recent);
    let elapsed = f64::from(e.seconds());
    let tail = f64::from(e.tail);
    let overall = elapsed / past;
    let recent_span = e.between(e.low, e.low + width)?;
    let latest = (recent_span + tail) / last;
    if !(0.75..=1.25).contains(&overall) || !(0.7..=1.3).contains(&latest) {
        return None;
    }
    // Compare completed ticks with completed ticks. A normal wait for the
    // next one-point change should not make an early prediction flicker.
    // Old traces can have missing checks. Count verified outcomes, not
    // just charges, before relaxing the early prediction limits.
    if (history.len() < TRAIN + CHECKS
        || history.iter().filter(|old| old.score.is_some()).count() < CHECKS)
        && consistent_fine_history(history)
        && (e.largest != 1
            || e.online * 10 < e.seconds() * 9
            || !(0.9..=1.1).contains(&((elapsed - tail) / past))
            || !(0.9..=1.1).contains(&(recent_span / last))
            || tail * f64::from(width) > 1.5 * last)
    {
        return None;
    }
    remaining.sort_unstable_by(f64::total_cmp);
    let fast = remaining[0] - tail;
    let slow = remaining.last()? - tail;
    if fast < 900. || slow > fast * 1.45 || tail > fast * 0.2 {
        return None;
    }
    Some(((fast * 0.9).floor() as u32, (slow * 1.1).ceil() as u32))
}

impl Habits {
    pub(super) fn empty(&self) -> bool {
        self.recent.is_empty()
            && self.fragments.is_empty()
            && self.current.is_none()
            && self.pending.is_none()
    }

    // Old chart data can contribute only if it has a matching confirmed
    // session boundary. Never interpolate through a break in recording.
    pub(super) fn replay(points: &VecDeque<Point>, sessions: &VecDeque<Session>) -> Self {
        let mut model = Self::default();
        let mut charges = sessions.iter().peekable();
        let mut through = 0;
        for p in points {
            while let Some(s) = charges.next_if(|s| s.start <= p.time) {
                if p.gap && p.charging {
                    model.interrupt(false);
                }
                through = s.end;
                model.observe(s.from, true, s.start);
            }
            if p.charging && p.time > through {
                model.interrupt(false);
                continue;
            }
            if p.gap && !p.charging {
                model.interrupt(false);
            }
            model.observe(p.percent, p.charging, p.time);
        }
        model
    }

    pub(super) fn sanitize(&mut self, now: i64) {
        let valid = |e: &Episode| e.valid() && (0..=WINDOW).contains(&now.saturating_sub(e.end));
        self.recent.retain(|e| {
            valid(e) && e.reliable() && e.score.is_none_or(|(v, _)| (-100..=999).contains(&v))
        });
        self.recent.truncate(KEEP);
        self.fragments.retain(|e| valid(e) && e.reliable());
        self.fragments.truncate(KEEP);
        if self
            .current
            .as_ref()
            .is_some_and(|t| !valid(&t.data) || t.last < t.data.end || t.last > now)
        {
            self.current = None;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(time, _, e)| !valid(e) || !e.reliable() || *time != e.end)
        {
            self.pending = None;
        }
    }
    fn keep_fragment(&mut self, mut e: Episode) {
        if e.reliable() {
            e.score = None;
            self.fragments.push_back(e);
            if self.fragments.len() > KEEP {
                self.fragments.pop_front();
            }
        }
    }
    pub(super) fn interrupt(&mut self, sleep: bool) -> bool {
        let pending = self.pending.take().is_some();
        if !sleep && self.current.is_some() {
            self.blocked = true;
        }
        if sleep && let Some(t) = &mut self.current {
            return !std::mem::replace(&mut t.sleeping, true) || pending;
        }
        if let Some(t) = self.current.take() {
            self.keep_fragment(t.data);
            return true;
        }
        pending
    }

    pub(super) fn observe(&mut self, pct: i32, charging: bool, now: i64) -> bool {
        if !(0..=100).contains(&pct) {
            return self.interrupt(false);
        }
        while self
            .fragments
            .front()
            .is_some_and(|e| now.saturating_sub(e.end) > WINDOW)
        {
            self.fragments.pop_front();
        }
        while self
            .recent
            .front()
            .is_some_and(|e| now.saturating_sub(e.end) > WINDOW)
        {
            self.recent.pop_front();
        }
        if charging {
            if let Some(t) = self.current.take() {
                self.blocked = true;
                self.pending = t.finish(now).map(|e| (now, pct, e));
                return true;
            }
            if let Some((time, first, e)) = &self.pending {
                let duration = now.saturating_sub(*time);
                if duration > MAX_GAP {
                    self.pending = None;
                    return true;
                }
                // A jump on cable insertion is not charge evidence.
                if duration >= 60 && pct > *first && pct > e.low + 1 {
                    self.blocked = e.score.is_none();
                    self.recent.push_back(self.pending.take().unwrap().2);
                    if self.recent.len() > KEEP {
                        self.recent.pop_front();
                    }
                    return true;
                }
            }
            return false;
        }
        self.pending = None;
        let t = self.current.get_or_insert_with(|| Trace::start(pct, now));
        let before = t.data.low;
        if !t.push(pct, now) {
            self.blocked = true;
            let prior = std::mem::replace(t, Trace::start(pct, now));
            if now.saturating_sub(prior.last) > HOUR {
                self.keep_fragment(prior.data);
            }
            return true;
        }
        if before > pct
            && let Some(level) = target(&self.recent)
        {
            let span = t.data.top - level;
            for i in 0..2 {
                let gate = t.data.top - span * (i as i32 + 1) / 3;
                if before > gate
                    && pct <= gate
                    && let Some((lo, hi)) = candidate(&self.recent, t)
                {
                    t.checks[i] = Some((now, lo, hi));
                }
            }
        }
        false
    }

    pub(super) fn stats(&self, now: i64, pct: i32, allow: bool, verified: bool) -> Learning {
        let mut l = Learning {
            charges: self.recent.len(),
            target: target(&self.recent),
            min_current_steps: MIN_CURRENT_STEPS,
            ..Default::default()
        };
        let current = self.current.as_ref().filter(|t| {
            !t.sleeping && t.data.low == pct && (0..=HOUR).contains(&now.saturating_sub(t.last))
        });
        if let Some(t) = current {
            l.current_steps = t.data.steps;
            l.current_drop = t.data.drop();
            l.min_current_drop = t.data.min_current_drop(l.target.unwrap_or(0));
        }
        let mut sums = [(0., 0, 100, 0); 10];
        let mut errors = Vec::new();
        let mut weight = 0.;
        let mut weighted_bias = 0.;
        let mut hits = 0;
        for e in self.recent.iter().chain(&self.fragments).chain(
            self.current
                .iter()
                .map(|t| &t.data)
                .filter(|e| e.reliable()),
        ) {
            l.points += e.drop();
            l.online_hours += f64::from(e.online) / 3600.;
            l.elapsed_hours += f64::from(e.seconds()) / 3600.;
            for (i, (seconds, n, lo, hi)) in sums.iter_mut().enumerate() {
                if overlap(e.low, e.top, i) > 0 {
                    *lo = (*lo).min(e.low.max(i as i32 * 10));
                    *hi = (*hi).max(e.top.min(i as i32 * 10 + 10));
                }
                *n += overlap(e.low, e.top, i);
                *seconds += f64::from(e.bands[i]);
            }
        }
        // Only completed, confirmed recharges can validate a prediction.
        // Both frozen checkpoints from the same discharge share one score.
        for e in &self.recent {
            if let Some((v, hit)) = e.score {
                let scale = (2 * i64::from(e.seconds())).max(30 * DAY);
                let w = 1. / (1. + now.saturating_sub(e.end).max(0) as f64 / scale as f64);
                weight += w;
                weighted_bias += w * f64::from(v);
                errors.push(f64::from(v));
                hits += usize::from(hit);
            }
        }
        for (seconds, n, lo, hi) in sums {
            if n > 0 && seconds > 0. {
                l.bands.push((lo, hi, f64::from(n) * 3600. / seconds));
            }
        }
        l.tests = errors.len();
        if !errors.is_empty() {
            l.error = Some(middle(errors.iter().map(|v| v.abs()).collect()));
            l.bias = Some(weighted_bias / weight);
            l.coverage = Some(100. * hits as f64 / errors.len() as f64);
        }
        // A slow, fine gauge can provide additional independent evidence
        // before the next recharge. Never substitute that for a real endpoint.
        let mature = verified
            && self
                .recent
                .iter()
                .rev()
                .take(3)
                .all(|e| i64::from(e.seconds()) >= 14 * DAY && e.steps >= 20)
            && l.coverage == Some(100.)
            && errors.iter().all(|e| e.abs() <= 10.);
        let fine = consistent_fine_history(&self.recent);
        (l.required_charges, l.required_tests) = if fine || mature {
            (FINE_CHARGES, RECENT_CHECKS)
        } else {
            (TRAIN + CHECKS, CHECKS)
        };
        let depth = self
            .recent
            .iter()
            .rev()
            .take(3)
            .map(Episode::drop)
            .min()
            .unwrap_or(0);
        // Unlike l.points, only discharges ending in a confirmed recharge
        // count against this gate. Ongoing traces and fragments never vote.
        l.charge_drop = self.recent.iter().map(Episode::drop).sum();
        l.required_drop = if fine {
            FINE_DEPTH * FINE_CHARGES as i32
        } else {
            (depth * 3).clamp(90, 150)
        };
        let accuracy_ok = l.error.is_some_and(|v| v <= 20.)
            && l.bias.is_some_and(|v| v.abs() <= 12.)
            && hits * 4 >= errors.len() * 3
            && errors.iter().all(|v| v.abs() <= 35.);
        let mut recent = self.recent.iter().rev().take(RECENT_CHECKS);
        l.required_recent_tests = RECENT_CHECKS;
        l.recent_tests = recent.clone().filter(|e| e.score.is_some()).count();
        // A missing recent check blocks an estimate but is not an accuracy failure.
        l.validation_failed = l.tests >= l.required_tests
            && (!accuracy_ok
                || recent.any(|e| e.score.is_some_and(|(v, hit)| !hit || v.abs() > 20)));
        if allow
            && !self.blocked
            && l.charge_drop >= l.required_drop
            && l.charges >= l.required_charges
            && l.tests >= l.required_tests
            && !l.validation_failed
            && l.recent_tests == l.required_recent_tests
            && let Some(t) = current
            && let Some((lo, hi)) = candidate(&self.recent, t)
        {
            l.next = Some((f64::from(lo) / 3600., f64::from(hi) / 3600.));
        }
        l
    }
}

pub(super) fn integrate(bands: &[u32; 10], bottom: i32, top: i32, lo: i32, hi: i32) -> Option<f64> {
    if lo < bottom || hi > top || lo >= hi {
        return None;
    }
    let mut total = 0.;
    for (i, &seconds) in bands.iter().enumerate() {
        let n = overlap(lo, hi, i);
        if n > 0 {
            if seconds == 0 {
                return None;
            }
            total += f64::from(seconds) * f64::from(n) / f64::from(overlap(bottom, top, i));
        }
    }
    Some(total)
}

pub(super) fn add_drop(bands: &mut [u32; 10], low: i32, pct: i32, elapsed: u32) {
    let diff = low - pct;
    let mut assigned = 0;
    for (i, seconds) in bands.iter_mut().enumerate() {
        let used = overlap(pct, low, i) as u32;
        if used > 0 {
            let amount = elapsed * used / diff as u32;
            *seconds = seconds.saturating_add(amount);
            assigned += amount;
        }
    }
    let bucket = &mut bands[pct as usize / 10];
    *bucket = bucket.saturating_add(elapsed - assigned);
}
