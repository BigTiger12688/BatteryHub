//! Synthetic gauges and curves. No vendor or hardware identifiers.
use super::*;

const START: i64 = 1_780_000_000;
#[derive(Default)]
struct Replay {
    study: Study,
    reading: Option<Reading>,
    history: crate::history::History,
    now: i64,
}

fn profile() -> calibration::Profile {
    calibration::Profile {
        discharge: Some(std::array::from_fn(|i| 3000 + i as u16 * 50)),
        ..Default::default()
    }
}

impl Replay {
    fn tick(
        &mut self,
        profile: &calibration::Profile,
        raw: i32,
        mv: i32,
        charging: bool,
    ) -> Sample {
        self.now = self.now.max(START) + 60;
        let mut c = Component {
            percent: raw,
            charging,
            ..Default::default()
        };
        let stats = self.study.stats("test", "", "Percent", self.now);
        Source {
            now: self.now,
            mv,
            voltage_only: false,
            profile,
            low: 20,
        }
        .process(&mut self.reading, &mut c, stats);
        let d = Device {
            key: "test".into(),
            percent: c.percent,
            charging,
            ..Default::default()
        };
        self.history.observe(&d, self.now, &self.study);
        self.reading.as_ref().unwrap().previous.unwrap()
    }
    fn level(&mut self, raw: i32, estimate: i32) -> Sample {
        let p = profile();
        for _ in 0..7 {
            self.tick(&p, raw, 3000 + estimate * 10, false);
        }
        self.tick(&p, raw, 3000 + estimate * 10, false)
    }
    fn evidence(&self) -> serde_json::Value {
        self.study.report()["batteries"][0]["voltage"].clone()
    }
}

#[test]
fn either_sign_of_sustained_bias_falls_back_and_interrupts_runtime_learning() {
    for bias in [-15, 15] {
        let mut r = Replay::default();
        for raw in (66..=70).rev() {
            assert!(r.level(raw, raw + bias).calibrated);
        }
        assert_eq!(r.evidence()["fit"], "learning");
        let s = r.level(65, 65 + bias);
        assert_eq!(s.rejected_curve, Some(65 + bias));
        assert_eq!(s.display, 65);
        assert!(!s.calibrated);
        assert_eq!(r.evidence()["fit"], "fallback");
        assert_eq!(r.evidence()["bias"], bias);
        let history = serde_json::to_value(&r.history).unwrap();
        let series = &history["series"]["test"];
        assert!(
            series["samples"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["percent"] == 65 && p["gap"] == true)
        );
        assert_eq!(series["sessions"], serde_json::json!([]));
        // Reboot does not erase the comparison or count a new charge.
        r.study = serde_json::from_slice(&serde_json::to_vec(&r.study).unwrap()).unwrap();
        r.reading = None;
        assert_eq!(r.level(64, 64 + bias).display, 64);
        assert_eq!(r.level(63, 64).rejected_curve, Some(64));
        for raw in (48..63).rev() {
            r.level(raw, raw + 1);
        }
        assert_eq!(r.evidence()["levels"], 12);
        assert_eq!(r.evidence()["fit"], "consistent");
        assert!(r.level(47, 48).calibrated);
    }
}

#[test]
fn frozen_coarse_and_inconsistent_meters_do_not_overrule_the_curve() {
    for levels in [
        vec![60; 50],
        vec![90, 80, 70, 60, 50, 40, 30],
        vec![65, 64, 65, 64, 65, 64, 65, 64],
    ] {
        let mut r = Replay::default();
        for raw in levels {
            assert!(r.level(raw, raw - 12).calibrated);
        }
        assert_eq!(r.evidence()["fit"], "learning");
    }
    let mut r = Replay::default();
    for raw in (50..70).rev() {
        assert!(
            r.level(raw, raw + if raw % 2 == 0 { 14 } else { -14 })
                .calibrated
        );
    }
    assert_eq!(r.evidence()["fit"], "learning");
}

#[test]
fn plug_wake_and_short_bursts_are_not_independent_comparisons() {
    let mut r = Replay::default();
    let p = profile();
    for raw in 50..70 {
        for i in 0..10 {
            r.tick(&p, raw, 3900 + (i % 2) * 9, true);
        }
        for _ in 0..2 {
            r.tick(&p, raw, 3800, false);
        }
        r.study.pause("test", true);
        for _ in 0..3 {
            r.tick(&p, raw, 3800, false);
        }
    }
    assert_eq!(r.evidence()["chargingMv"], 9);
    assert_eq!(r.evidence()["levels"], 0);
    for _ in 0..20 {
        r.tick(&p, 55, 3800, false);
    }
    assert_eq!(r.evidence()["quietMv"], 0);
    assert_eq!(r.evidence()["quiet"], true);
    assert_eq!(r.evidence()["levels"], 1);
    for raw in (43..54).rev() {
        for i in 0..10 {
            r.tick(&p, raw, 3700 + 60 * (i % 2), false);
        }
    }
    assert_eq!(r.evidence()["levels"], 1);
    assert_eq!(r.evidence()["quiet"], false);
}

#[test]
fn changed_curves_expiration_low_and_charge_never_inherit_a_veto() {
    for expire in [true, false] {
        let mut r = Replay::default();
        for raw in (50..60).rev() {
            r.level(raw, raw + 15);
        }
        assert_eq!(r.evidence()["fit"], "fallback");
        assert_eq!(r.tick(&profile(), 10, 3700, false).display, 10);
        let plugged = r.tick(&profile(), 12, 3850, true);
        assert_eq!(plugged.rejected_curve, None);
        assert_eq!(plugged.candidate, 12);
        r.study = serde_json::from_slice(&serde_json::to_vec(&r.study).unwrap()).unwrap();
        r.reading = None;
        let mut p = profile();
        if expire {
            r.now += 30 * 86400;
        } else {
            p.discharge.as_mut().unwrap()[0] -= 5;
        }
        assert!(r.tick(&p, 55, 3700, false).calibrated);
        assert_eq!(r.evidence()["fit"], "learning");
        assert_eq!(r.evidence()["levels"], 0);
    }
}

#[test]
fn evidence_is_local_and_stale_verdicts_expire_even_with_new_samples() {
    let mut r = Replay::default();
    for raw in (60..=65).rev() {
        r.level(raw, raw + 16);
    }
    assert_eq!(r.evidence()["fit"], "fallback");
    // Alternating codes cannot validate a previous verdict indefinitely.
    for i in 0..17 {
        r.now += 2 * 86400;
        r.reading = None;
        let raw = 70 + i % 2;
        r.level(raw, raw + 16);
    }
    assert_eq!(r.evidence()["levels"], 12);
    assert_eq!(r.evidence()["fit"], "learning");
    assert!(r.level(57, 73).calibrated);
}

#[test]
fn short_staircase_and_an_opposite_final_outlier_do_not_trigger_fallback() {
    let mut r = Replay::default();
    for raw in (64..=70).rev() {
        for _ in 0..5 {
            r.tick(&profile(), raw, 3000 + (raw + 12) * 10, false);
        }
    }
    assert_eq!(r.evidence()["fit"], "learning");
    assert!(r.level(63, 51).calibrated);
    assert_eq!(r.evidence()["fit"], "learning");
    assert_eq!(r.evidence()["levels"], 8);
}
