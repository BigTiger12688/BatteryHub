//! Keep the observation time of each field across cache hits and partial packets.
//! Monotonic time controls precedence; Unix time is only for diagnostics.
use super::parts::Parts;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reception {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<String>,
    pub samples: Vec<Sample>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub name: String,
    #[serde(default)]
    pub raw: i32,
    #[serde(default)]
    pub charging: bool,
    #[serde(skip)]
    pub(crate) repeated: bool,
    pub source: String,
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_source: Option<String>,
}
fn unknown_part(c: &mut crate::Component) -> crate::Component {
    crate::Component {
        name: std::mem::take(&mut c.name),
        percent: -1,
        status: "unknown".into(),
        ..Default::default()
    }
}

impl crate::Device {
    // Two providers can deliver different slices of the same observation
    // in one scan. Only join packets with the exact same set of live gauges.
    // A tie with different values is ambiguous at second resolution.
    pub(crate) fn join_crossed_clocks(&mut self, old: &Self) -> bool {
        let (Some(new), Some(prev)) = (&self.reception, &old.reception) else {
            return false;
        };
        if self.battery_summary != old.battery_summary
            || self.voltage_only != old.voltage_only
            || new.samples.is_empty()
            || new.samples.len() != prev.samples.len()
            || new.samples.len() != self.batteries.len().max(1)
            || self.batteries.len() != old.batteries.len()
        {
            return false;
        }
        let mut ahead = false;
        let mut behind = false;
        for (i, s) in new.samples.iter().enumerate() {
            let mut matches = prev.samples.iter().filter(|p| p.name == s.name);
            let Some(p) = matches.next() else {
                return false;
            };
            let status = s.status_at.unwrap_or(s.at);
            let before = p.status_at.unwrap_or(p.at);
            let reports = |d: &Self| {
                if d.batteries.is_empty() {
                    s.name.is_empty()
                } else {
                    d.batteries
                        .iter()
                        .any(|c| c.name == s.name && c.reporting())
                }
            };
            if matches.next().is_some()
                || new.samples[..i].iter().any(|x| x.name == s.name)
                || !reports(self)
                || !reports(old)
                || p.source != s.source
                || p.step != s.step
                || (s.at == p.at && s.raw != p.raw)
                || (status == before && s.charging != p.charging)
            {
                return false;
            }
            ahead |= s.at > p.at || status > before;
            behind |= s.at < p.at || status < before;
        }
        ahead && behind && self.merge_power_patch(old)
    }

    // A newly measured sibling may accompany bytes queued before Forget.
    // Keep the fresh part without ever storing the deleted readings again.
    pub(crate) fn discard_retired_parts(&mut self, cutoff: i64) {
        let Some(r) = &mut self.reception else { return };
        let count = r.samples.len();
        r.samples.retain(|s| s.at > cutoff);
        if count != r.samples.len() && !self.batteries.is_empty() {
            for c in &mut self.batteries {
                if c.reporting() && !r.samples.iter().any(|s| s.name == c.name) {
                    *c = unknown_part(c);
                }
            }
            self.summarize_batteries();
        }
    }

    /// A patch may contain a new level for one part and delayed bytes for
    /// another. Never promote a stale value just because a sibling changed.
    pub(crate) fn merge_interrupted_parts(&mut self, previous: &Reception, disconnected: bool) {
        let Some(new) = &mut self.reception else {
            return;
        };
        let mut changed = false;
        for s in &mut new.samples {
            let Some(p) = previous
                .samples
                .iter()
                .find(|p| p.name == s.name && p.source == s.source && p.step == s.step)
            else {
                continue;
            };
            if (s.at < p.at || (disconnected && s.at == p.at && s.raw == p.raw))
                && let Some(c) = self
                    .batteries
                    .iter_mut()
                    .find(|c| c.name == s.name && c.reporting())
            {
                *c = unknown_part(c);
                s.clone_from(p);
                changed = true;
            }
            s.repeated |= s.at == p.at && s.raw == p.raw;
        }
        if changed {
            self.summarize_batteries();
        }
    }

    pub(crate) fn merge_power_patch(&mut self, old: &Self) -> bool {
        let (Some(new), Some(previous)) = (&mut self.reception, &old.reception) else {
            return true;
        };
        if new.entirely_older_than(previous) {
            return false;
        }
        if !old.current_battery_report() && old.cached_at.is_none() {
            return true;
        }
        let mut changed = false;
        for s in &mut new.samples {
            let Some(prior) = previous
                .samples
                .iter()
                .find(|p| p.name == s.name && p.source == s.source && p.step == s.step)
            else {
                continue;
            };
            let at = s.status_at.unwrap_or(s.at);
            let old_at = prior.status_at.unwrap_or(prior.at);
            // A previously rejected cell remains unknown while its cached
            // sample is carried by subsequent updates to the other cells.
            if prior.repeated
                && s.at == prior.at
                && s.raw == prior.raw
                && old
                    .batteries
                    .iter()
                    .any(|c| c.name == s.name && c.percent < 0 && c.status == "unknown")
                && let Some(c) = self
                    .batteries
                    .iter_mut()
                    .find(|c| c.name == s.name && c.reporting())
            {
                *c = unknown_part(c);
                changed = true;
                continue;
            }
            if s.at >= prior.at && at >= old_at {
                continue;
            }
            if s.name.is_empty() && self.batteries.is_empty() && old.batteries.is_empty() {
                if s.at < prior.at {
                    self.percent = prior.raw;
                    self.level.clone_from(&old.level);
                    self.full = old.full;
                    self.full_signal = old.full_signal;
                    self.low_signal = old.low_signal;
                    self.millivolts = old.millivolts;
                }
                if at < old_at {
                    self.charging = prior.charging;
                }
            } else if let Some(c) = self
                .batteries
                .iter_mut()
                .find(|c| c.name == s.name && c.reporting())
                && let Some(before) = old
                    .batteries
                    .iter()
                    .find(|c| c.name == s.name && c.reporting())
            {
                if s.at < prior.at {
                    let charging = c.charging;
                    c.clone_from(before);
                    c.percent = prior.raw;
                    c.charging = charging;
                }
                if at < old_at {
                    c.charging = prior.charging;
                }
                changed = true;
            } else if s.at < prior.at
                && let Some(c) = self
                    .batteries
                    .iter_mut()
                    .find(|c| c.name == s.name && c.reporting())
            {
                // A failed worker left the comparison clock but no verified
                // cell to restore. Keep the clock to reject further late
                // packets, without presenting the low byte as a new reading.
                *c = unknown_part(c);
                s.clone_from(prior);
                changed = true;
                continue;
            } else {
                continue;
            }
            if at < old_at {
                s.status_at = Some(old_at);
                s.status_source = Some(
                    prior
                        .status_source
                        .as_ref()
                        .unwrap_or(&prior.source)
                        .clone(),
                );
                s.charging = prior.charging;
            }
            if s.at < prior.at {
                // An implicit status clock originally belonged to the packet,
                // not to the newer gauge restored above.
                s.status_at.get_or_insert(at);
                s.at = prior.at;
                s.raw = prior.raw;
            }
        }
        if changed {
            self.summarize_batteries();
        }
        true
    }
}

impl Reception {
    // A duplicate from the same batch can advance just one clock or one
    // component. Require every previously observed field to be preserved.
    pub(crate) fn dominates(&self, old: &Self) -> bool {
        let mut newer = false;
        for p in &old.samples {
            let Some(s) = self
                .samples
                .iter()
                .find(|s| s.name == p.name && s.source == p.source && s.step == p.step)
            else {
                return false;
            };
            let status = s.status_at.unwrap_or(s.at);
            let previous = p.status_at.unwrap_or(p.at);
            if s.at < p.at
                || status < previous
                || (s.at == p.at && s.raw != p.raw)
                || (status == previous && s.charging != p.charging)
            {
                return false;
            }
            newer |= s.at > p.at || status > previous;
        }
        newer
    }

    // Notification delivery can lag behind a full scan. Only discard a patch
    // proven older for every part, never a new source, finer replacement,
    // newer charging flag or a change inside the same timestamp second.
    pub(crate) fn entirely_older_than(&self, previous: &Self) -> bool {
        !self.samples.is_empty()
            && self.samples.iter().all(|s| {
                previous.samples.iter().any(|old| {
                    s.name == old.name
                        && s.source == old.source
                        && s.step == old.step
                        && s.at < old.at
                        && s.status_at.unwrap_or(s.at) < old.status_at.unwrap_or(old.at)
                })
            })
    }

    // A charging-only notification carrying the last cached gauge cannot
    // make a sleeping receiver live. A changed byte in the same second can.
    pub(crate) fn no_new_gauge(&self, previous: &[Sample]) -> bool {
        !self.samples.is_empty()
            && self.samples.iter().all(|s| {
                previous.iter().any(|p| {
                    s.name == p.name
                        && s.source == p.source
                        && s.step == p.step
                        && (s.at < p.at || (s.at == p.at && s.raw == p.raw))
                })
            })
    }

    // Some providers report the cable and the level together. A cable flip
    // after a deferral cannot restore the old gauge, even in the same second.
    pub(crate) fn replays_interrupted(&self, previous: &Self, now: i64, deferred: bool) -> bool {
        self.no_new_gauge(&previous.samples)
            && (self
                .samples
                .iter()
                .all(|s| s.at < now || s.status_at.is_some() || s.repeated)
                || (deferred
                    && self.samples.iter().any(|s| {
                        previous
                            .samples
                            .iter()
                            .any(|p| p.name == s.name && p.charging != s.charging)
                    })))
    }

    pub(crate) fn mark_repeats(&mut self, previous: &Self) -> bool {
        for s in &mut self.samples {
            s.repeated = previous.samples.iter().any(|old| {
                old.name == s.name
                    && old.source == s.source
                    && old.step == s.step
                    && old.at == s.at
                    && old.raw == s.raw
            });
        }
        self.replayed_levels()
    }
    pub(crate) fn replayed_levels(&self) -> bool {
        !self.samples.is_empty() && self.samples.iter().all(|s| s.repeated)
    }
    pub(crate) fn repeated(&self, part: &str) -> bool {
        self.samples.iter().any(|s| s.repeated && s.name == part)
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Stamp {
    pub time: Instant,
    pub source: &'static str,
    pub step: Option<u8>,
}
fn unix(at: Instant) -> i64 {
    // A single fixed origin avoids rounding the same cached event into
    // different seconds during subsequent polls.
    static CLOCK: std::sync::OnceLock<(Instant, i64)> = std::sync::OnceLock::new();
    let (start, epoch) =
        *CLOCK.get_or_init(|| (Instant::now(), chrono::Utc::now().timestamp_millis()));
    (epoch + at.saturating_duration_since(start).as_millis() as i64
        - start.saturating_duration_since(at).as_millis() as i64)
        / 1000
}
impl Stamp {
    pub fn sample(self, name: String, status: Option<Stamp>, raw: i32, charging: bool) -> Sample {
        Sample {
            name,
            raw,
            charging,
            repeated: false,
            source: self.source.into(),
            at: unix(self.time),
            step: self.step,
            status_at: status.map(|s| unix(s.time)),
            status_source: status.map(|s| s.source.into()),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Observed {
    pub value: Parts,
    pub stamps: [Option<Stamp>; 3],
    status: [Option<Stamp>; 3],
}
impl Observed {
    pub fn new(value: Parts, time: Instant, source: &'static str, step: Option<u8>) -> Self {
        Self {
            value,
            stamps: value
                .levels
                .map(|l| l.map(|_| Stamp { time, source, step })),
            status: [None; 3],
        }
    }
    pub fn expire(mut self, now: Instant, ttl: Duration) -> Option<Self> {
        for i in 0..3 {
            if self.stamps[i].is_some_and(|s| now.saturating_duration_since(s.time) >= ttl) {
                self.value.levels[i] = None;
                self.stamps[i] = None;
                self.status[i] = None;
            }
        }
        self.value
            .levels
            .iter()
            .any(Option::is_some)
            .then_some(self)
    }
    /// Once a later observation has supplied a level or charging flag, an older
    /// packet cannot replace it just because the later source disappeared.
    pub fn monotonic(mut self, latest: &mut [Option<Instant>; 3]) -> Option<Self> {
        for (i, previous) in latest.iter_mut().enumerate() {
            let Some(stamp) = self.status[i].or(self.stamps[i]) else {
                continue;
            };
            if previous.is_some_and(|t| stamp.time < t) {
                self.value.levels[i] = None;
                self.stamps[i] = None;
                self.status[i] = None;
            } else {
                *previous = Some(stamp.time);
            }
        }
        self.value
            .levels
            .iter()
            .any(Option::is_some)
            .then_some(self)
    }
    pub fn combine(self, other: Self, window: Duration) -> Self {
        self.combine_at(other, window, Instant::now())
    }
    pub fn combine_at(mut self, other: Self, window: Duration, now: Instant) -> Self {
        if self.value.single != other.value.single {
            return self;
        }
        for i in 0..3 {
            let (Some(mut candidate), Some(new)) = (other.value.levels[i], other.stamps[i]) else {
                continue;
            };
            let mut status = other.status[i];
            if let (Some(current), Some(old)) = (self.value.levels[i].as_mut(), self.stamps[i]) {
                // Each side may already combine a fine gauge and a later
                // charging flag. Compare their clocks independently.
                let last = self.status[i].unwrap_or(old);
                let incoming = status.unwrap_or(new);
                // Choose the gauge independently of argument order. An older
                // fine value must still agree within one coarse step and fit
                // the freshness window. A zero window never revives old data.
                let prefer_fine = |fine: Stamp, coarse: Stamp| {
                    matches!((fine.step,coarse.step),(Some(a),Some(b)) if a<b
                        && current.percent.abs_diff(candidate.percent)<b
                        && (fine.time==coarse.time ||
                            now.max(coarse.time).saturating_duration_since(fine.time)<window))
                };
                let use_incoming = if new.time <= old.time {
                    prefer_fine(new, old)
                } else {
                    !prefer_fine(old, new)
                };
                if !use_incoming {
                    if incoming.time > last.time {
                        current.charging = candidate.charging;
                        self.status[i] = Some(incoming);
                    }
                    continue;
                }
                if incoming.time < last.time {
                    candidate.charging = current.charging;
                    status = Some(last);
                }
            }
            self.value.levels[i] = Some(candidate);
            self.stamps[i] = Some(new);
            self.status[i] = status;
        }
        self
    }
    pub fn describe(self, rule: &str, report: &mut Reception) {
        let names = crate::hid::system::part_names(rule);
        for (i, name) in names.into_iter().enumerate() {
            if let (Some(stamp), Some(level)) = (self.stamps[i], self.value.levels[i]) {
                report.samples.push(stamp.sample(
                    if self.value.single {
                        String::new()
                    } else {
                        name
                    },
                    self.status[i],
                    level.percent.into(),
                    level.charging,
                ));
            }
        }
        if report.state.is_empty() {
            report.state = "received".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parts::Level;
    use super::*;
    #[test]
    fn patch_merges_siblings_without_resurrecting_earlier_low_bytes() {
        let pair = |a, b, t1, t2| {
            crate::Device{
            batteries:vec![crate::Component{name:"L".into(),percent:a,..Default::default()},crate::Component{name:"R".into(),percent:b,..Default::default()}],percent:a.min(b),
            reception:Some(serde_json::from_value(serde_json::json!({"state":"received","samples":[{"name":"L","source":"radio","raw":a,"at":t1},{"name":"R","source":"radio","raw":b,"at":t2}]})).unwrap()),..Default::default()
        }
        };
        let old = pair(70, 60, 100, 100);
        let mut newer = pair(2, 59, 98, 101);
        assert!(newer.merge_power_patch(&old));
        assert_eq!((newer.percent, newer.batteries[0].percent), (59, 70));
        assert_eq!(newer.reception.as_ref().unwrap().samples[0].at, 100);
        let mut same = pair(67, 58, 100, 100);
        assert!(same.merge_power_patch(&old));
        assert_eq!(same.percent, 58);
        assert!(!pair(2, 3, 87, 88).merge_power_patch(&old));
    }

    #[test]
    fn delayed_level_never_reverts_a_newer_charge_transition() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let frame = |s, pct, charging, step| {
            Observed::new(
                Parts::buds([Level::new(pct, charging), None, None]).unwrap(),
                at(s),
                "radio",
                Some(step),
            )
        };
        let window = Duration::from_secs(10);
        let combined = frame(0, 87, true, 1).combine_at(frame(3, 80, false, 10), window, at(3));
        let delayed = frame(2, 86, true, 1);
        for merged in [
            combined.combine_at(delayed, window, at(4)),
            delayed.combine_at(combined, window, at(4)),
        ] {
            assert_eq!(merged.value.levels[0], Level::new(86, false));
            assert_eq!(merged.stamps[0].unwrap().time, at(2));
            assert_eq!(merged.status[0].unwrap().time, at(3));
        }
    }

    #[test]
    fn gauge_selection_is_symmetric_without_extending_a_precise_samples_age() {
        let t = Instant::now();
        let frame = |at, pct, step, charging| {
            Observed::new(
                Parts::buds([Level::new(pct, charging), None, None]).unwrap(),
                at,
                "source",
                Some(step),
            )
        };
        let span = Duration::from_secs(10);
        let fine = frame(t, 87, 1, false);
        for (delta, age, coarse, expected) in [
            (1, 1, 80, 87),
            (1, 9, 80, 87),
            (1, 10, 80, 80),
            (2, 3, 70, 70),
            (1, 2, 77, 77),
        ] {
            let radio = frame(t + Duration::from_secs(delta), coarse, 10, true);
            for (a, b) in [(fine, radio), (radio, fine)] {
                let r = a.combine_at(b, span, t + Duration::from_secs(age));
                assert_eq!(r.value.levels[0], Level::new(expected, true));
                assert_eq!(
                    r.stamps[0].unwrap().time,
                    if expected == 87 {
                        t
                    } else {
                        t + Duration::from_secs(delta)
                    }
                );
                assert_eq!(
                    a.combine_at(b, Duration::ZERO, t + span).value.levels[0],
                    Level::new(coarse, true)
                );
            }
        }
        let same = frame(t, 80, 10, true);
        for (a, b) in [(fine, same), (same, fine)] {
            assert_eq!(
                a.combine_at(b, span, t).value.levels[0],
                Level::new(87, false)
            );
        }
    }

    #[test]
    fn compare_resolution_per_part_without_freezing_charge_or_expired_values() {
        let now = Instant::now();
        let before = now - Duration::from_secs(2);
        let detail = Observed::new(
            Parts::buds([Level::new(87, false), None, Level::new(40, true)]).unwrap(),
            before,
            "fine",
            Some(1),
        );
        let broadcast = |level| {
            Observed::new(
                Parts::buds([Level::new(level, true), Level::new(70, false), None]).unwrap(),
                now,
                "coarse",
                Some(10),
            )
        };
        let merged = detail.combine(broadcast(80), Duration::from_secs(10));
        assert_eq!(
            merged.value.levels,
            [
                Level::new(87, true),
                Level::new(70, false),
                Level::new(40, true)
            ]
        );
        assert_eq!(merged.stamps[0].unwrap().time, before);
        assert_eq!(merged.status[0].unwrap().time, now);
        assert_eq!(
            detail
                .combine(broadcast(60), Duration::from_secs(10))
                .value
                .levels[0],
            Level::new(60, true)
        );
        assert_eq!(
            detail
                .combine(broadcast(80), Duration::from_secs(1))
                .value
                .levels[0],
            Level::new(80, true)
        );
        assert_eq!(
            merged
                .expire(now, Duration::from_secs(2))
                .unwrap()
                .value
                .levels,
            [None, Level::new(70, false), None]
        );
        assert!(
            merged
                .expire(now + Duration::from_secs(3), Duration::from_secs(2))
                .is_none()
        );
    }
}
