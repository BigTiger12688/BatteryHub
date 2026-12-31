//! Small battery charts for device cards, popups and native icons. Keep
//! time, extrema and breaks while bounding both IPC and raster work.
use super::{GapReason, HOUR, History, MAX_GAP, Point, RETENTION, Series, valid_time};
use serde::Serialize;

pub const CHART_WINDOWS: [u16; 8] = [1, 6, 12, 24, 72, 168, 336, 720];
const BUCKETS: usize = 48;
pub const CHART_LIMIT: usize = BUCKETS * 4;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub struct ChartPoint {
    /// Horizontal position within the requested time range, in basis points.
    pub at: u16,
    pub percent: u8,
    pub gap: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bridge: bool,
    pub charging: bool,
}

impl Series {
    /// Rendering hint only. Look at a small local neighborhood, including
    /// samples outside the viewport, so zooming does not reclassify a gap.
    /// Use the typical stored interval, not the configured polling interval:
    /// stable devices write far fewer chart samples than radio reports.
    fn short_gap(&self, index: usize, a: Point, b: Point) -> bool {
        let elapsed = b.time - a.time;
        if !(1..=12 * 60).contains(&elapsed)
            || b.gap_reason.is_some_and(|r| !r.soft())
            || a.charging
            || b.charging
            || !(0..=1).contains(&(a.percent - b.percent))
            || (a.time < self.model_start && self.model_start <= b.time)
        {
            return false;
        }
        let charge = self.sessions.partition_point(|s| s.end < a.time);
        if self.sessions.get(charge).is_some_and(|s| s.start <= b.time) {
            return false;
        }
        // Legacy charts only have a bool. Require independent nearby evidence
        // of comparable sampling and never infer the reason for an old break.
        let mut spans = [0i64; 8];
        let mut n = 0;
        for i in index.saturating_sub(4).max(1)..=(index + 4).min(self.samples.len() - 1) {
            if i == index {
                continue;
            }
            let (p, q) = (&self.samples[i - 1], &self.samples[i]);
            let dt = q.time - p.time;
            if (1..=1800).contains(&dt)
                && !p.charging
                && !q.charging
                && q.gap_reason.is_none_or(GapReason::soft)
                && (0..=1).contains(&(p.percent - q.percent))
            {
                spans[n] = dt;
                n += 1;
            }
        }
        if b.gap_reason.is_none() && n < 2 {
            return false;
        }
        let typical = if n == 0 {
            60
        } else {
            spans[..n].sort_unstable();
            spans[(n - 1) / 2]
        };
        // A brief missed reading may span multiple normal reports. Old,
        // unexplained interruptions get a tighter bound than known silence.
        let limit = if b.gap_reason.is_none() {
            8 * 60
        } else {
            12 * 60
        };
        elapsed <= (typical * 3).clamp(90, limit)
    }

    /// Samples are appended in time order. History sanitization also removes
    /// duplicates and out-of-order records read from older files.
    pub(super) fn chart_points(&self, since: i64, now: i64) -> impl Iterator<Item = Point> + '_ {
        let since = since.max(now.saturating_sub(RETENTION));
        let start = self.samples.partition_point(|p| p.time < since);
        self.samples
            .range(start..)
            .enumerate()
            .take_while(move |(_, p)| p.time <= now)
            .filter(|(_, p)| valid_time(p.time) && (0..=100).contains(&p.percent))
            .scan(None::<Point>, move |last, (i, sample)| {
                let mut p = *sample;
                p.gap = last.is_some_and(|previous| {
                    p.gap
                        || !(1..=MAX_GAP).contains(&(p.time - previous.time))
                        || (p.percent - previous.percent).abs() > 25
                        || (!previous.charging && !p.charging && p.percent - previous.percent >= 5)
                });
                p.bridge = p.gap && last.is_some_and(|prev| self.short_gap(start + i, prev, p));
                *last = Some(p);
                Some(p)
            })
    }
}

impl History {
    pub fn latest_sample_at(&self, key: &str) -> Option<i64> {
        self.series.get(key)?.samples.back().map(|p| p.time)
    }

    pub fn chart(&self, key: &str, now: i64, hours: u16) -> Vec<ChartPoint> {
        let Some(series) = self.series.get(key) else {
            return Vec::new();
        };
        if !CHART_WINDOWS.contains(&hours) {
            return Vec::new();
        }
        let span = i64::from(hours) * HOUR;
        let since = now.saturating_sub(span);
        let mut points = Vec::new();
        for p in series.chart_points(since, now) {
            let elapsed = p.time.saturating_sub(since).clamp(0, span);
            points.push(ChartPoint {
                at: ((elapsed * 10_000 + span / 2) / span) as u16,
                percent: p.percent as u8,
                gap: p.gap,
                bridge: p.bridge,
                charging: p.charging,
            });
        }
        if points.len() <= CHART_LIMIT {
            return points;
        }
        // First preserve extrema. Use spare slots for *both* ends of a hard
        // gap, so a two-minute interruption need not erase a whole bucket.
        let mut keep = vec![false; points.len()];
        let mut offset = 0;
        let bucket = |p: &ChartPoint| (usize::from(p.at) * BUCKETS / 10_001).min(BUCKETS - 1);
        for group in points.chunk_by(|a, b| bucket(a) == bucket(b)) {
            let mut lo = 0;
            let mut hi = 0;
            for (i, p) in group.iter().enumerate() {
                if p.percent < group[lo].percent {
                    lo = i;
                }
                if p.percent > group[hi].percent {
                    hi = i;
                }
            }
            for i in [0, lo, hi, group.len() - 1] {
                keep[offset + i] = true;
            }
            offset += group.len();
        }
        let mut spare = CHART_LIMIT - keep.iter().filter(|&&v| v).count();
        for i in (1..points.len()).rev() {
            if spare == 0 {
                break;
            }
            if (points[i].gap && !points[i].bridge) || points[i - 1].charging != points[i].charging
            {
                let needed = usize::from(!keep[i - 1]) + usize::from(!keep[i]);
                if needed <= spare {
                    keep[i - 1] = true;
                    keep[i] = true;
                    spare -= needed;
                }
            }
        }
        let mut selected = Vec::with_capacity(CHART_LIMIT - spare);
        let mut start = 0;
        for (i, _) in keep.iter().enumerate().filter(|(_, keep)| **keep) {
            let mut p = points[i];
            let omitted = &points[start..=i];
            p.gap = omitted.iter().any(|q| q.gap);
            // A single hard boundary vetoes a guide across the entire
            // collapsed range, even if the last break was a short one.
            p.bridge = p.gap
                && omitted.iter().all(|q| !q.charging && (!q.gap || q.bridge))
                && selected.last().is_some_and(|prev: &ChartPoint| {
                    !prev.charging
                        && (0..=1).contains(&(i32::from(prev.percent) - i32::from(p.percent)))
                });
            selected.push(p);
            start = i + 1;
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{DAY, Session};
    const NOW: i64 = 1_800_000_000;

    fn history(data: &[(i64, i32, bool)]) -> History {
        let mut history = History::default();
        let s = history.series.entry("mouse".into()).or_default();
        s.samples
            .extend(data.iter().map(|&(ago, percent, gap)| Point {
                time: NOW - ago,
                percent,
                gap,
                charging: false,
                ..Point::default()
            }));
        history
    }

    #[test]
    fn old_files_keep_real_points_and_unknown_breaks_are_only_guides_with_evidence() {
        let raw = serde_json::json!({"series":{"mouse":{"samples":[
            {"time":NOW-7200,"percent":60,"gap":false,"charging":false},
            {"time":NOW-240,"percent":59,"gap":true,"charging":false,"bridge":true},
            {"time":NOW-180,"percent":59,"gap":true,"charging":false},
            {"time":NOW-120,"percent":59,"gap":true,"charging":false},
            {"time":NOW-60,"percent":58,"gap":true,"charging":false},
            {"time":NOW,"percent":59,"gap":true,"charging":false}
        ]}}});
        let h: History = serde_json::from_value(raw).unwrap();
        let before = serde_json::to_value(&h).unwrap();
        let points = h.chart("mouse", NOW, 24);
        assert_eq!(
            points.iter().map(|p| p.bridge).collect::<Vec<_>>(),
            [false, false, true, true, true, false]
        );
        let full: Vec<_> = h.series["mouse"].chart_points(NOW - DAY, NOW).collect();
        assert!(
            full.iter()
                .zip(&points)
                .all(|(p, q)| p.gap == q.gap && p.bridge == q.bridge)
        );
        assert_eq!(before, serde_json::to_value(&h).unwrap());
        assert!(!before.to_string().contains("bridge"));
        assert!(h.series["mouse"].samples.iter().skip(1).all(|p| p.gap));
        let sparse = history(&[(120, 71, false), (0, 71, true)]);
        assert!(!sparse.chart("mouse", NOW, 1)[1].bridge);
    }

    #[test]
    fn charge_sessions_identity_changes_and_explicit_breaks_veto_short_guides() {
        let mut h = history(&[(120, 55, false), (60, 55, true), (0, 55, true)]);
        let s = h.series.get_mut("mouse").unwrap();
        for reason in [
            GapReason::Offline,
            GapReason::Replacement,
            GapReason::Source,
            GapReason::MissingPart,
            GapReason::Paused,
            GapReason::Charge,
            GapReason::SystemPause,
            GapReason::LongGap,
            GapReason::Correction,
            GapReason::Unknown,
        ] {
            s.samples[1].gap_reason = Some(reason);
            assert!(!s.chart_points(NOW - HOUR, NOW).nth(1).unwrap().bridge);
        }
        s.samples[1].gap_reason = Some(GapReason::RadioSilent);
        assert!(s.chart_points(NOW - HOUR, NOW).nth(1).unwrap().bridge);
        s.model_start = NOW - 100;
        assert!(!s.chart_points(NOW - HOUR, NOW).nth(1).unwrap().bridge);
        s.model_start = 0;
        s.sessions.push_back(Session {
            start: NOW - 95,
            end: NOW - 80,
            from: 55,
            to: 55,
            active: false,
            completed: false,
        });
        assert!(!s.chart_points(NOW - HOUR, NOW).nth(1).unwrap().bridge);
        s.sessions.clear();
        s.samples[0].charging = true;
        assert!(!s.chart_points(NOW - HOUR, NOW).nth(1).unwrap().bridge);
    }

    #[test]
    fn density_and_hard_boundary_survive_thumbnail_reduction() {
        let mut h = history(
            &(0..240)
                .rev()
                .map(|i| (60 * i, 66, true))
                .collect::<Vec<_>>(),
        );
        let s = h.series.get_mut("mouse").unwrap();
        for p in &mut s.samples {
            p.gap_reason = Some(GapReason::Cached);
        }
        s.samples[10].gap_reason = Some(GapReason::Offline);
        let result = h.chart("mouse", NOW, 24);
        assert!(result.len() <= CHART_LIMIT);
        assert!(result.iter().skip(1).all(|p| p.gap));
        assert_eq!(result.iter().filter(|p| p.gap && !p.bridge).count(), 1);
        let boundary = result
            .windows(2)
            .find(|pair| pair[1].gap && !pair[1].bridge)
            .unwrap();
        assert!((6..=7).contains(&(boundary[1].at - boundary[0].at)));
        assert!(result.iter().filter(|p| p.bridge).count() > 10);
    }

    #[test]
    fn break_reason_survives_snapshot_and_cannot_be_downgraded() {
        let mut h = history(&[(120, 80, false)]);
        let s = h.series.get_mut("mouse").unwrap();
        assert!(s.pause_for(GapReason::Timeout));
        assert!(s.pause_for(GapReason::Offline));
        assert!(!s.pause_for(GapReason::Cached));
        let mut restored: History =
            serde_json::from_value(serde_json::to_value(h.snapshots().0).unwrap()).unwrap();
        let d = crate::Device {
            key: "mouse".into(),
            connected: true,
            percent: 80,
            ..Default::default()
        };
        assert!(restored.record(&d, NOW));
        let p = restored.series["mouse"].samples.back().unwrap();
        assert_eq!(p.gap_reason, Some(GapReason::Offline));
        assert!(p.gap && !p.bridge);
        assert!(restored.series["mouse"].pending_gap.is_none());
    }

    #[test]
    fn miniatures_use_real_intervals_and_the_history_pages_breaks() {
        let h = history(&[
            (26 * HOUR, 80, false),
            (20 * HOUR, 79, true),
            (5 * HOUR, 69, false),
            (HOUR, 67, false),
            (1800, 76, false),
            (900, 72, true),
            (0, 71, false),
            (-600, 68, false),
        ]);
        let d = crate::Device {
            key: "mouse".into(),
            ..Default::default()
        };
        let full = h.summary(&d, NOW, 1);
        let small = h.chart(&d.key, NOW, 24);
        assert_eq!(small.len(), 6);
        for (p, q) in small.iter().zip(&full.points) {
            assert_eq!(
                (i32::from(p.percent), p.gap, p.charging),
                (q.percent, q.gap, q.charging)
            );
        }
        assert_eq!(
            small.iter().map(|p| p.gap).collect::<Vec<_>>(),
            [false, true, false, true, true, false]
        );
        assert_eq!(
            h.chart(&d.key, NOW, 1)
                .iter()
                .map(|p| p.at)
                .collect::<Vec<_>>(),
            [0, 5000, 7500, 10_000]
        );
        assert!(h.chart("keyboard", NOW, 1).is_empty());
        for n in [0, 2, 721, u16::MAX] {
            assert!(h.chart(&d.key, NOW, n).is_empty());
        }
    }

    #[test]
    fn dense_samples_never_join_an_omitted_break_or_erase_a_short_spike() {
        let mut h = history(
            &(0..16_000)
                .rev()
                .map(|i| (i * 122, 50, i == 6123))
                .collect::<Vec<_>>(),
        );
        let s = h.series.get_mut("mouse").unwrap();
        s.samples[1100].percent = 90;
        s.samples[1100].charging = true;
        s.samples[1108].percent = 30;
        let view = h.chart("mouse", NOW, 720);
        assert!(view.len() <= CHART_LIMIT);
        assert!(view.windows(2).all(|p| p[0].at <= p[1].at));
        assert_eq!(view.last().unwrap().at, 10_000);
        assert!(view.iter().any(|p| p.percent == 90 && p.charging));
        assert!(view.iter().any(|p| p.percent == 30));
        assert!(view.iter().any(|p| p.at > 7000 && p.gap));
        assert_eq!(h.latest_sample_at("mouse"), Some(NOW));
        h.clear(Some("mouse"));
        assert_eq!(h.latest_sample_at("mouse"), None);
        assert!(h.chart("mouse", NOW, 720).is_empty());
    }
}
