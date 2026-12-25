//! Immutable transport boundaries for scheduled vendor collections.
use serde::{Deserialize, Serialize};
use std::sync::{LazyLock, Mutex, MutexGuard};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Schedule {
    pub identity: String,
    #[serde(default)]
    pub exclude: Vec<String>,
    pub report_id: u8,
    pub length: u16,
    pub prefix: Vec<u8>,
    #[serde(rename = "payloadLengthBE")]
    pub payload_length_be: Option<[usize; 3]>,
    #[serde(default)]
    pub limits: Vec<(usize, u8)>,
    pub detail: Option<(String, usize, u8)>,
}

pub(super) struct SharedInput {
    pub product: (u16, u16),
    pub collection: (u16, u16),
    pub report: (u8, u16),
    pub output: Vec<u8>,
    pub prefix: Vec<u8>,
    pub interval_sec: u16,
    pub via: &'static str,
    pub spec: Schedule,
    pub name: String,
    pub kind: String,
    pub template: String,
    pub transaction: Mutex<()>,
}

impl SharedInput {
    pub fn valid_frame(&self, r: &[u8]) -> bool {
        if r.len() != usize::from(self.report.1)
            || r.first() != Some(&self.report.0)
            || !r[1..].starts_with(&self.prefix)
        {
            return false;
        }
        if let Some([offset, start, min]) = self.spec.payload_length_be {
            let Some([hi, lo]) = r.get(offset..).and_then(|b| b.first_chunk::<2>()) else {
                return false;
            };
            if start > r.len()
                || !(min..=r.len() - start).contains(&usize::from(u16::from_be_bytes([*hi, *lo])))
            {
                return false;
            }
        }
        self.spec
            .limits
            .iter()
            .all(|(i, max)| r.get(*i).is_some_and(|value| value <= max))
    }
}
pub(super) static SHARED: LazyLock<Vec<SharedInput>> = LazyLock::new(|| {
    let base = &*super::engine::BASE;
    base.adapters
        .values()
        .filter_map(|a| {
            let spec = a.poll.clone()?;
            let template = a
                .config
                .reports
                .first()
                .expect("missing scheduled template")
                .clone();
            let wire = base.wire(&a.id, &template).unwrap();
            Some(SharedInput {
                product: super::models::pair(&a.id).expect("invalid schedule id"),
                collection: wire.collection,
                report: (spec.report_id, spec.length),
                output: wire.request.clone(),
                prefix: spec.prefix.clone(),
                interval_sec: a.config.interval_sec.expect("missing interval"),
                via: super::WIRELESS,
                spec,
                name: a.name.clone(),
                kind: serde_json::to_value(a.config.icon)
                    .unwrap()
                    .as_str()
                    .unwrap_or("other")
                    .to_owned(),
                template,
                transaction: Mutex::new(()),
            })
        })
        .collect()
});

pub(super) fn shared(pair: (u16, u16)) -> Option<&'static SharedInput> {
    static INDEX: LazyLock<std::collections::BTreeMap<(u16, u16), usize>> = LazyLock::new(|| {
        SHARED
            .iter()
            .enumerate()
            .map(|(i, d)| (d.product, i))
            .collect()
    });
    INDEX.get(&pair).map(|&i| &SHARED[i])
}

pub(super) fn pause(pair: (u16, u16)) -> Result<Option<MutexGuard<'static, ()>>, String> {
    shared(pair)
        .map(|d| {
            d.transaction
                .try_lock()
                .map_err(|_| "正在读取设备，请稍后重试".to_owned())
        })
        .transpose()
}

pub(super) fn reserved(pair: (u16, u16)) -> bool {
    super::safety::blocked_product(pair) || excluded(pair)
}
pub(super) fn excluded(pair: (u16, u16)) -> bool {
    static EXCLUDED: LazyLock<std::collections::BTreeSet<(u16, u16)>> = LazyLock::new(|| {
        SHARED
            .iter()
            .flat_map(|d| &d.spec.exclude)
            .filter_map(|s| super::models::pair(s))
            .collect()
    });
    EXCLUDED.contains(&pair)
}
