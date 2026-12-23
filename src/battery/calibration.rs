//! Numeric calibration only. Never choose a driver or issue a query here.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Default, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Profile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_seconds: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charge_signal: Option<bool>,
    // Voltage-only reports may have irregular knots. Units are mV and
    // tenths of a percent, sorted by voltage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voltage_only: Option<Vec<[u16; 2]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charge_curve: Option<ChargeCurve>,
    #[serde(skip)]
    pub discharge: Option<[u16; 21]>,
    #[serde(skip)]
    pub settings: super::options::Options,
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChargeCurve {
    rising: Vec<[u16; 2]>,
    topping: Vec<[u16; 2]>,
    peak_mv: u16,
    drop_mv: u16,
}

fn valid(points: &[[u16; 2]], ascending: bool) -> bool {
    (2..=512).contains(&points.len())
        && points
            .iter()
            .all(|[mv, p]| (500..=20000).contains(mv) && *p <= 1000)
        && points.windows(2).all(|w| {
            w[0][0] < w[1][0]
                && if ascending {
                    w[0][1] <= w[1][1]
                } else {
                    w[0][1] >= w[1][1]
                }
        })
}

fn interpolate(points: &[[u16; 2]], mv: i32) -> i32 {
    let i = points.partition_point(|p| i32::from(p[0]) < mv);
    if i == 0 {
        return (i32::from(points[0][1]) + 5) / 10;
    }
    if i == points.len() {
        return (i32::from(points[i - 1][1]) + 5) / 10;
    }
    let [x, y] = points[i - 1].map(i32::from);
    let [end, z] = points[i].map(i32::from);
    let span = end - x;
    (y * span + (mv - x) * (z - y) + 5 * span) / (10 * span)
}

impl Profile {
    pub fn valid(&self) -> bool {
        !matches!(self.step_percent, Some(0 | 51..))
            && !matches!(self.sample_seconds, Some(0 | 1800..))
            && self.voltage_only.as_ref().is_none_or(|p| valid(p, true))
            && self.charge_curve.as_ref().is_none_or(|c| {
                valid(&c.rising, true)
                    && valid(&c.topping, false)
                    && (c.rising[0][0]..=c.rising.last().unwrap()[0]).contains(&c.peak_mv)
                    && (1..=500).contains(&c.drop_mv)
            })
    }
    pub fn voltage(&self, mv: i32) -> Option<i32> {
        Some(interpolate(self.voltage_only.as_deref()?, mv))
    }
    pub fn charging(&self, mv: i32, peak: i32) -> Option<i32> {
        let c = self.charge_curve.as_ref()?;
        let topping = peak >= i32::from(c.peak_mv) && peak - mv >= i32::from(c.drop_mv);
        Some(interpolate(
            if topping { &c.topping } else { &c.rising },
            mv,
        ))
    }
    pub fn estimate(&self, mv: i32) -> Option<i32> {
        let points = self.discharge.as_ref()?;
        // Outside the calibrated range prefer a device report to an extrapolated endpoint.
        if !(i32::from(points[0])..=i32::from(points[20])).contains(&mv) {
            return None;
        }
        let i = points.partition_point(|&p| i32::from(p) < mv);
        if i == 0 {
            return Some(0);
        }
        let low = i32::from(points[i - 1]);
        let span = i32::from(points[i]) - low;
        Some((i as i32 - 1) * 5 + ((mv - low) * 5 + span / 2) / span)
    }
    /// Mirror the existing half-point rounding band at the upper endpoint.
    /// The caller must have already observed the final interval in the table.
    pub fn near_maximum(&self, mv: i32) -> bool {
        self.discharge.as_ref().is_some_and(|p| {
            let max = i32::from(p[20]);
            mv > max && mv - max <= (max - i32::from(p[19])) / 10
        })
    }
}
pub(crate) fn lookup(id: Option<(u16, u16)>) -> Arc<Profile> {
    static DEFAULT: std::sync::LazyLock<Arc<Profile>> = std::sync::LazyLock::new(Default::default);
    id.and_then(|(v, p)| crate::hid::models::power(v, p))
        .unwrap_or_else(|| DEFAULT.clone())
}
