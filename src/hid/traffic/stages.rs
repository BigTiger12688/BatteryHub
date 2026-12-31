//! Per-command HID diagnostics. The batch owns the measurements until its
//! logical key is known. A scope, reservation or cached reply alone is free.
use super::CURRENT;
use serde::{Deserialize, Serialize, de};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::hid) enum Stage {
    Directory,
    Measurement,
    #[default]
    Other,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Sample {
    stage: Stage,
    first_attempts: u64,
    first_timeouts: u64,
    // Includes unrelated packets, not necessarily malformed reports.
    // Count affected requests, never retain the packet or its contents.
    #[serde(skip_serializing_if = "is_zero")]
    unmatched_first_attempts: u64,
    retries: u64,
    late_replies: u64,
    suppressed_retries: u64,
    first_responses: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_first_response_ms: Option<u64>,
    last_duration_ms: u64,
    gap_ms: u64,
    first_reply_extra_ms: u64,
    trial: bool,
    rollbacks: u64,
    active_attempts: u64,
    active_timeouts: u64,
    idle_attempts: u64,
    idle_timeouts: u64,
}

// One aggregate per enum value, including when reading a disk checkpoint.
#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct Totals(Vec<Sample>);

impl<'de> Deserialize<'de> for Totals {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Rows;
        impl<'de> de::Visitor<'de> for Rows {
            type Value = Totals;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("one entry per HID stage")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Totals, A::Error> {
                let mut rows = Totals::default();
                while let Some(row) = seq.next_element::<Sample>()? {
                    if rows.0.iter().any(|r| r.stage == row.stage) {
                        return Err(de::Error::custom("duplicate HID stage"));
                    }
                    rows.0.push(row);
                }
                Ok(rows)
            }
        }
        d.deserialize_seq(Rows)
    }
}

impl Totals {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn add(&mut self, next: Sample) {
        let Some(m) = self.0.iter_mut().find(|r| r.stage == next.stage) else {
            self.0.push(next);
            return;
        };
        m.first_attempts += next.first_attempts;
        m.first_timeouts += next.first_timeouts;
        m.unmatched_first_attempts += next.unmatched_first_attempts;
        m.retries += next.retries;
        m.late_replies += next.late_replies;
        m.suppressed_retries += next.suppressed_retries;
        m.first_responses += next.first_responses;
        m.last_first_response_ms = next.last_first_response_ms.or(m.last_first_response_ms);
        m.last_duration_ms = next.last_duration_ms;
        m.gap_ms = next.gap_ms;
        m.first_reply_extra_ms = next.first_reply_extra_ms;
        m.trial = next.trial;
        m.rollbacks += next.rollbacks;
        m.active_attempts += next.active_attempts;
        m.active_timeouts += next.active_timeouts;
        m.idle_attempts += next.idle_attempts;
        m.idle_timeouts += next.idle_timeouts;
    }
}

#[derive(Default)]
struct Command {
    sent: Option<Instant>,
    answered: bool,
    sample: Sample,
}
impl Command {
    fn elapsed(&self) -> Option<u64> {
        Some(self.sent?.elapsed().as_millis() as u64)
    }
    fn account(&self, totals: &mut Totals) {
        if let Some(ms) = self.elapsed() {
            totals.add(Sample {
                last_duration_ms: ms,
                ..self.sample
            });
        }
    }
}

#[derive(Default)]
pub(super) struct Recorder {
    completed: Totals,
    current: Command,
    measurement_retried: bool,
}
impl Recorder {
    pub(super) fn measurement_retried(&self) -> bool {
        self.measurement_retried
    }
    fn select(&mut self, stage: Stage) -> Stage {
        self.current.account(&mut self.completed);
        let old = std::mem::take(&mut self.current);
        self.current.sample.stage = stage;
        old.sample.stage
    }
    pub(super) fn write(&mut self, retry: bool, activity: impl FnOnce() -> Option<bool>) {
        if !retry && self.current.sent.is_some() {
            // An unscoped handshake can contain multiple independent commands.
            self.select(self.current.sample.stage);
        }
        let cmd = &mut self.current;
        let m = &mut cmd.sample;
        if retry {
            m.retries += 1;
        } else {
            m.first_attempts = 1;
            match activity() {
                Some(true) => m.active_attempts = 1,
                Some(false) => m.idle_attempts = 1,
                None => {}
            }
        }
        cmd.sent.get_or_insert_with(Instant::now);
    }
    pub(super) fn timeout(&mut self) {
        let cmd = &mut self.current;
        let m = &mut cmd.sample;
        if !cmd.answered && m.retries == 0 {
            // A second receive timeout on the same write is not a new sample.
            m.first_timeouts = m.first_attempts;
            m.active_timeouts = m.active_attempts;
            m.idle_timeouts = m.idle_attempts;
        }
    }
    fn unmatched(&mut self) {
        let cmd = &mut self.current;
        if !cmd.answered && cmd.sent.is_some() && cmd.sample.retries == 0 {
            cmd.sample.unmatched_first_attempts = 1;
        }
    }
    pub(super) fn reply(&mut self, late: bool) {
        let cmd = &mut self.current;
        let Some(ms) = cmd.elapsed() else { return };
        let m = &mut cmd.sample;
        m.late_replies += u64::from(late);
        if !cmd.answered {
            // Correlate the timeout, retry and accepted response on one
            // command. Other reports on this collection aren't a battery
            // reply or proof of user input. Keep them diagnostic only.
            self.measurement_retried |= m.stage == Stage::Measurement
                && m.first_timeouts > 0
                && m.retries > 0
                && m.active_attempts == 0;
            cmd.answered = true;
            // After a resend the original request cannot be identified.
            if m.retries == 0 {
                m.first_responses = 1;
                m.last_first_response_ms = Some(ms);
            }
        }
    }
    pub(super) fn suppressed_retry(&mut self) {
        if self.current.sent.is_some() {
            self.current.sample.suppressed_retries += 1;
        }
    }
    pub(super) fn account(&self, totals: &mut Totals) {
        for &m in &self.completed.0 {
            totals.add(m);
        }
        self.current.account(totals);
    }
}

fn recording<T>(f: impl FnOnce(&mut Recorder) -> T) -> Option<T> {
    CURRENT.with_borrow_mut(|b| {
        let batch = b.as_mut().filter(|b| !b.remote && !b.done)?;
        Some(f(&mut batch.stages))
    })
}

/// A guard is local to this thread and this command, including early exits.
#[must_use]
pub(in crate::hid) struct Scope(Option<Stage>, std::marker::PhantomData<std::rc::Rc<()>>);
impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(previous) = self.0 {
            recording(|r| r.select(previous));
        }
    }
}
pub(in crate::hid) fn stage(kind: Stage) -> Scope {
    Scope(recording(|r| r.select(kind)), std::marker::PhantomData)
}
/// Custom layouts validate a complete set outside the inner read function.
/// Keep the final command open until the batch accepts or rejects that set.
pub(in crate::hid) fn stage_command(kind: Stage) {
    recording(|r| r.select(kind));
}
pub(in crate::hid) fn stage_gap(ms: u64, trial: bool) {
    recording(|r| {
        r.current.sample.gap_ms = ms;
        r.current.sample.trial = trial;
    });
}
pub(in crate::hid) fn stage_extra(ms: u64) {
    recording(|r| r.current.sample.first_reply_extra_ms = ms);
}
pub(in crate::hid) fn stage_rollback() {
    recording(|r| r.current.sample.rollbacks += 1);
}
pub(in crate::hid) fn stage_reply() {
    recording(|r| r.reply(false));
}
pub(in crate::hid) fn unmatched_frame() {
    recording(Recorder::unmatched);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::traffic::{self, Diagnostic, Report};
    use serde_json::json;

    #[test]
    fn writes_belong_to_their_own_stage_even_on_early_exits() {
        let key = "test:traffic:scoped-stages";
        let _batch = traffic::known((0x7103, 0xF013), key, Default::default());
        {
            let _scope = stage(Stage::Directory);
            assert!(traffic::reserve());
            assert!(traffic::io(true));
            traffic::timeout();
            traffic::timeout();
            traffic::late_reply();
            stage_reply(); // The command also returned its accepted reply.
        }
        {
            let _scope = stage(Stage::Measurement);
            stage_gap(40, true);
            stage_extra(50);
            assert!(traffic::io(true));
            traffic::timeout();
            traffic::attempt(true, || {
                traffic::attempt(true, || assert!(traffic::io(true)));
            });
            traffic::timeout();
            stage_reply();
            stage_rollback();
        }
        assert!(traffic::io(true));
        traffic::timeout();
        traffic::suppressed_retry();
        traffic::finish(None, Report::Gauge);
        let d = traffic::snapshot(key).unwrap();
        traffic::forget(Some(key));
        assert_eq!((d.sends, d.retries, d.timeouts), (4, 1, 5));
        let [directory, measurement, other] = d.stages.0.as_slice() else {
            panic!("missing stage");
        };
        assert_eq!(directory.stage, Stage::Directory);
        assert_eq!((directory.first_attempts, directory.first_timeouts), (1, 1));
        assert_eq!((directory.first_responses, directory.late_replies), (1, 1));
        assert!(directory.last_first_response_ms.unwrap() <= directory.last_duration_ms);
        assert_eq!(measurement.stage, Stage::Measurement);
        assert_eq!((measurement.first_timeouts, measurement.retries), (1, 1));
        assert_eq!(measurement.first_responses, 0);
        assert_eq!(measurement.first_reply_extra_ms, 50);
        assert!(measurement.last_first_response_ms.is_none());
        assert_eq!(
            (measurement.gap_ms, measurement.trial, measurement.rollbacks),
            (40, true, 1)
        );
        assert_eq!(other.stage, Stage::Other);
        assert_eq!((other.first_attempts, other.suppressed_retries), (1, 1));
        assert_eq!((other.gap_ms, other.rollbacks), (0, 0));
    }

    #[test]
    fn reservations_and_read_only_transfers_never_create_writes() {
        let key = "test:traffic:no-stage";
        let _batch = traffic::known((0x7104, 0xF013), key, Default::default());
        let _scope = stage(Stage::Measurement);
        stage_gap(40, true);
        assert!(traffic::reserve());
        traffic::attempt(true, || assert!(traffic::io(false)));
        stage_reply();
        traffic::finish(None, Report::Status);
        let d = traffic::snapshot(key).unwrap();
        traffic::forget(Some(key));
        assert!(d.stages.is_empty());
        assert_eq!((d.sends, d.retries), (0, 1));
    }

    #[test]
    fn only_known_input_sources_supply_activity_evidence_for_the_first_write() {
        let mut totals = Totals::default();
        for active in [Some(true), Some(false), None] {
            let mut r = Recorder::default();
            r.write(false, || active);
            r.reply(false);
            r.write(false, || active);
            r.timeout();
            r.write(true, || panic!("a resend must not sample activity"));
            r.timeout();
            r.account(&mut totals);
        }
        let [m] = totals.0.as_slice() else {
            panic!("expected a single aggregate")
        };
        assert_eq!((m.first_attempts, m.first_timeouts, m.retries), (6, 3, 3));
        assert_eq!((m.active_attempts, m.active_timeouts), (2, 1));
        assert_eq!((m.idle_attempts, m.idle_timeouts), (2, 1));
        assert_eq!(m.first_responses, 3);
        assert!(m.last_first_response_ms.is_some());
    }

    #[test]
    fn a_matched_recovery_does_not_depend_on_unrelated_hid_reports() {
        for (active, unmatched, late) in [
            (Some(true), false, false),
            (Some(false), true, false),
            (None, true, false),
            (None, false, true),
            (None, false, false),
            (Some(false), false, false),
        ] {
            let mut r = Recorder::default();
            r.select(Stage::Measurement);
            r.write(false, || active);
            if unmatched {
                r.unmatched();
                r.unmatched();
            }
            r.timeout();
            if late {
                r.reply(true);
            } else {
                r.write(true, || None);
                r.reply(false);
            }
            assert_eq!(r.measurement_retried(), active != Some(true) && !late);
            assert_eq!(
                r.current.sample.unmatched_first_attempts,
                u64::from(unmatched)
            );
            assert_eq!(r.current.sample.first_timeouts, 1);
        }
    }

    #[test]
    fn idle_evidence_must_come_from_the_same_measurement_command() {
        let mut r = Recorder::default();
        for stage in [Stage::Directory, Stage::Other] {
            r.select(stage);
            r.write(false, || None);
            r.timeout();
            r.write(true, || None);
        }
        r.select(Stage::Measurement);
        r.write(false, || None);
        r.timeout();
        r.write(false, || None);
        r.write(true, || None);
        assert!(!r.measurement_retried());
        r.write(false, || None);
        r.timeout();
        r.write(true, || None);
        assert!(!r.measurement_retried());
        r.select(Stage::Other);
        r.write(false, || None);
        r.reply(false);
        assert!(!r.measurement_retried());
        r.select(Stage::Measurement);
        r.write(false, || None);
        r.timeout();
        r.write(true, || None);
        r.reply(false);
        assert!(r.measurement_retried());
    }

    #[test]
    fn checkpoints_are_optional_bounded_and_strip_non_diagnostic_data() {
        let old: Diagnostic = serde_json::from_value(json!({"sends":4})).unwrap();
        assert!(json!(old).get("stages").is_none());
        let row = json!({"stage":"directory", "firstAttempts":2, "path":"private", "raw":[1]});
        let d: Diagnostic = serde_json::from_value(json!({"stages":[row]})).unwrap();
        let saved = json!(d);
        assert_eq!(saved["stages"][0]["firstAttempts"], 2);
        assert!(saved["stages"][0].get("unmatchedFirstAttempts").is_none());
        let counted = json!({"stages":[{"stage":"measurement","unmatchedFirstAttempts":1}]});
        let counted: Diagnostic = serde_json::from_value(counted).unwrap();
        assert_eq!(json!(counted)["stages"][0]["unmatchedFirstAttempts"], 1);
        assert!(saved["stages"][0].get("path").is_none());
        assert!(saved["stages"][0].get("raw").is_none());
        assert!(serde_json::from_value::<Diagnostic>(json!({"stages":[row, row]})).is_err());
        assert!(
            serde_json::from_value::<Diagnostic>(json!({"stages":[{"stage":"private"}]})).is_err()
        );
    }
}
