use super::*;
use crate::hid::attached::Attached;
use std::time::Instant;
static ATTEMPTS: Attached<Attempts> = Attached::new();

pub(super) fn sync(present: &impl Fn(&String) -> bool) {
    ATTEMPTS.sync(present);
}

#[derive(Default)]
struct Attempts {
    answered: bool,
    first: Option<Instant>,
    misses: u8,
    backoffs: u8,
    retry: Option<Instant>,
}
impl Attempts {
    fn record(&mut self, ok: bool, now: Instant, [misses, secs, max]: [u16; 3]) {
        self.answered |= ok;
        if self.answered {
            self.retry = None;
            return;
        }
        let first = *self.first.get_or_insert(now);
        self.misses = self.misses.saturating_add(1);
        if u16::from(self.misses) >= misses
            && now.duration_since(first) >= Duration::from_secs(secs.into())
        {
            self.retry = Some(
                now + Duration::from_secs(
                    (u64::from(secs) << self.backoffs.min(4)).min(max.into()),
                ),
            );
            self.backoffs = self.backoffs.saturating_add(1);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Signature {
    names: Vec<(Vec<u8>, String)>,
    at: Vec<usize>,
    generic: Vec<String>,
    always: bool,
    prefer_product: bool,
    sibling: Option<[u16; 3]>,
    backoff: [u16; 3],
}
impl Signature {
    fn find(&self, r: &[u8]) -> Option<&str> {
        self.at.iter().find_map(|&i| {
            self.names
                .iter()
                .find_map(|(code, name)| r.get(i..)?.starts_with(code).then_some(name.as_str()))
        })
    }
    pub(super) fn run(&self, api: &HidApi, c: &DeviceInfo, f: &Flow) -> Option<Device> {
        if let Some([page, usage, iface]) = self.sibling {
            let p = super::super::special::sibling(api, c, page, Some(usage))?;
            if p.interface_number() != i32::from(iface) || !matches!(lengths(p), Some((0, 0, 1..)))
            {
                return None;
            }
        }
        let attempts = ATTEMPTS.get(super::super::identity::cache_key(c));
        if attempts
            .lock()
            .ok()?
            .retry
            .is_some_and(|t| Instant::now() < t)
        {
            return None;
        }
        let d = crate::hid::access::open(c, api).ok()?;
        let product = super::super::product(c, "");
        let generic = self.generic.iter().any(|name| product.contains(name));
        let mut name = None;
        let mut end = None;
        let result = f.execute(|s, q, a, test| {
            if std::ptr::eq(s, &f.steps[0]) {
                if !self.always && !generic {
                    return Some(vec![]);
                }
                return super::super::query(&d, q, s.timeout.into(), |r| {
                    if !test(r) {
                        return None;
                    }
                    Some((r.to_vec(), self.find(r)?))
                })
                .map(|(r, n)| {
                    name = Some(n);
                    r
                });
            }
            let end =
                *end.get_or_insert(Instant::now() + Duration::from_millis(f.deadline_ms?.into()));
            let left = end.checked_duration_since(Instant::now())?;
            let packet = if a % 2 == 1 { &s.alternate[..] } else { q };
            super::super::query(
                &d,
                packet,
                left.as_millis().clamp(1, s.timeout.into()) as u64,
                |r| test(r).then(|| r.to_vec()),
            )
        });
        if !super::super::traffic::denied() {
            attempts
                .lock()
                .ok()?
                .record(result.is_some(), Instant::now(), self.backoff);
        }
        let mut v = result?;
        if let Some(n) = name {
            v.name = n.to_string()
        } else if !generic && self.prefer_product && !product.is_empty() {
            v.name = product
        }
        Some(v)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_signature_table_and_checksum() {
        let cfg = engine::config("41E4:2001");
        let f = &cfg.flows[0];
        let s = f.signature.as_ref().unwrap();
        assert_eq!(s.names.len(), 20);
        for (code, name) in &s.names {
            for &pos in &s.at {
                let mut r = f.steps[0].request.clone();
                r[1] |= 128;
                r[2] = 1;
                r[19] = 0;
                r[pos..pos + code.len()].copy_from_slice(code);
                assert!(f.steps[0].accepts(&r));
                assert_eq!(s.find(&r), Some(name.as_str()));
                r[2] = 0;
                r[19] = r[..19].iter().copied().fold(0u8, u8::wrapping_add);
                assert!(f.steps[0].accepts(&r));
                r[19] ^= 1;
                assert!(!f.steps[0].accepts(&r))
            }
        }
        let mut attempts = Attempts::default();
        let t = Instant::now();
        for n in [0, 100, 301] {
            attempts.record(false, t + Duration::from_secs(n), s.backoff)
        }
        assert_eq!(attempts.retry, Some(t + Duration::from_secs(601)));
        attempts.record(true, t + Duration::from_secs(602), s.backoff);
        assert!(attempts.retry.is_none());
        assert_eq!(f.steps[1].alternate[19], 94)
    }
}
