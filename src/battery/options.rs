//! Declarative input semantics. Neither provenance nor a small step proves accuracy.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GaugeKind {
    #[default]
    Unknown,
    Percentage,
    CoarsePercentage,
    FuelGauge,
    VoltageOnly,
    Bars,
    StatusOnly,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    #[default]
    Unknown,
    Manufacturer,
    ManufacturerReference,
    Measured,
    Community,
    Generic,
    Learned,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Preferred {
    #[default]
    Auto,
    Reported,
    VoltageCurve,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    pub reported_level: GaugeKind,
    pub preferred_source: Preferred,
    pub curve_source: Origin,
    pub learning: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation_runs: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_correction: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_endpoints: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_at: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<[u16; 21]>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            reported_level: GaugeKind::Unknown,
            preferred_source: Preferred::Auto,
            curve_source: Origin::Unknown,
            learning: true,
            validation_runs: None,
            max_correction: None,
            learn_endpoints: None,

            resolution: None,
            low_at: None,
            curve: None,
        }
    }
}
impl Options {
    pub(crate) fn valid(&self) -> bool {
        !matches!(self.validation_runs, Some(0..=2 | 13..))
            && !matches!(self.max_correction, Some(4..))
            && !matches!(self.resolution, Some(0 | 51..))
            && !matches!(self.low_at, Some(51..))
            && self
                .curve
                .is_none_or(|v| v[0] >= 500 && v[20] <= 20000 && v.windows(2).all(|p| p[0] < p[1]))
            && !(self.reported_level == GaugeKind::VoltageOnly
                && self.preferred_source == Preferred::Reported)
            && !(matches!(self.reported_level, GaugeKind::Bars | GaugeKind::StatusOnly)
                && (self.preferred_source == Preferred::VoltageCurve || self.curve.is_some()))
    }
    pub(crate) fn apply(&self, p: &mut super::calibration::Profile) {
        p.step_percent = self.resolution.or(p.step_percent);
        p.discharge = self.curve.or(p.discharge);
        p.settings = self.clone();
    }
}
