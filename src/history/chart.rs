//! Small battery charts for device cards, popups and native icons. Keep
//! time, extrema and breaks while bounding both IPC and raster work.
use super::{HOUR, History, MAX_GAP, Point, RETENTION, Series, valid_time};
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
    pub charging: bool,
}

impl Series {
    /// Samples are appended in time order. History sanitization also removes
    /// duplicates and out-of-order records read from older files.
    pub(super) fn chart_points(&self, since: i64, now: i64) -> impl Iterator<Item = Point> + '_ {
        let since = since.max(now.saturating_sub(RETENTION));
        let start = self.samples.partition_point(|p| p.time < since);
        self.samples
            .range(start..)
            .take_while(move |p| p.time <= now)
            .filter(|p| valid_time(p.time) && (0..=100).contains(&p.percent))
            .copied()
            .scan(None::<Point>, |last, mut p| {
                p.gap = last.is_some_and(|previous| {
                    p.gap
                        || !(1..=MAX_GAP).contains(&(p.time - previous.time))
                        || (p.percent - previous.percent).abs() > 25
                        || (!previous.charging && !p.charging && p.percent - previous.percent >= 5)
                });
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
                charging: p.charging,
            });
        }
        if points.len() <= CHART_LIMIT {
            return points;
        }
        let mut selected = Vec::with_capacity(CHART_LIMIT);
        // Carry every omitted break forward to the next retained sample.
        // A single spike must not be lost in a dense month of flat readings.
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
            let mut start = 0;
            for i in [0, lo.min(hi), lo.max(hi), group.len() - 1] {
                if i < start {
                    continue;
                }
                let mut p = group[i];
                p.gap = group[start..=i].iter().any(|p| p.gap);
                selected.push(p);
                start = i + 1;
            }
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            }));
        history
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
