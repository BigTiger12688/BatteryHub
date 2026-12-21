//! Evidence from adjacent transactions on the authorized collection only.
//! A recurring order is a lead, never permission to send a command.
use super::sequence::{Exchange, exchanges};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_SPAN_MS: u64 = 1400;
const MAX_STEPS: usize = 8;

#[derive(Default)]
struct Pattern {
    count: usize,
    span: u64,
    example: Vec<(u64, usize)>,
    end: usize,
}

// Intern full (transport, payload) pairs within one analysis. Report IDs
// alone cannot distinguish subcommands. Never return opaque command bytes.
pub(super) fn discover(traces: &[Value], groups: &[Value]) -> Vec<Value> {
    let recordings = traces
        .iter()
        .filter_map(|t| Some((t["seq"].as_u64()?, exchanges(t))))
        .collect::<Vec<_>>();
    let mut commands = BTreeMap::new();
    let mut refs = BTreeMap::new();
    let mut patterns = BTreeMap::<Vec<usize>, Pattern>::new();
    for (seq, rows) in &recordings {
        let ids = rows
            .iter()
            .map(|r| {
                let next = commands.len();
                let id = *commands.entry((r.kind, r.bytes.as_slice())).or_insert(next);
                refs.insert((*seq, r.event), id);
                id
            })
            .collect::<Vec<_>>();
        for start in 0..rows.len() {
            let mut order = vec![];
            for (index, row) in rows.iter().enumerate().skip(start).take(MAX_STEPS) {
                let Some((_, delay, _)) = row.replies.last() else {
                    break;
                };
                let span = (row.ms - rows[start].ms).saturating_add(*delay);
                if span > MAX_SPAN_MS || order.contains(&ids[index]) {
                    break;
                }
                order.push(ids[index]);
                if order.len() < 2 {
                    continue;
                }
                let p = patterns.entry(order.clone()).or_default();
                if p.count == 0 {
                    p.end = row.event + row.replies.len();
                    p.example = rows[start..=index]
                        .iter()
                        .map(|r| (*seq, r.event))
                        .collect();
                }
                p.count += 1;
                p.span = p.span.max(span);
            }
        }
    }
    let mut ranked = patterns
        .into_iter()
        .filter(|(_, p)| p.count >= 2)
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(key, p)| {
        (
            std::cmp::Reverse(p.count),
            std::cmp::Reverse(key.len()),
            p.span,
        )
    });
    // Suppress shorter fragments of an equally well supported longer run.
    // Keep competing rotations when the cycle boundary is ambiguous.
    let mut kept: Vec<Vec<usize>> = vec![];
    let mut out = vec![];
    for (key, p) in ranked {
        if kept
            .iter()
            .any(|other| other.windows(key.len()).any(|w| w == key))
        {
            continue;
        }
        let links = key
            .iter()
            .map(|id| {
                groups
                    .iter()
                    .enumerate()
                    .filter_map(|(i, g)| {
                        let reference = (
                            g["request"][0].as_u64()?,
                            g["request"][1].as_u64()? as usize,
                        );
                        (refs.get(&reference) == Some(id)).then_some(i)
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        out.push(
            json!({"requests":p.example,"endEvent":p.end,"groupIndices":links,"repeats":p.count,"maxSpanMs":p.span}),
        );
        kept.push(key);
        if out.len() == 8 {
            break;
        }
    }
    out
}

pub(in crate::assist) struct Cycle<'a> {
    pub requests: Vec<usize>,
    pub span_ms: u64,
    pub replies: Vec<&'a [u8]>,
}

// The live driver sends each distinct command once, in first-use order.
// Responses can arrive out of slot order and a command can own several slots.
pub(in crate::assist) struct Plan<'a> {
    steps: Vec<&'a Value>,
    slots: Vec<(usize, &'a Value)>,
}

impl<'a> Plan<'a> {
    pub fn new(parts: &[&'a Value]) -> Self {
        let mut steps = Vec::new();
        let mut slots = Vec::new();
        for part in parts {
            let q = &part["query"];
            if q.is_null() {
                continue;
            }
            let index = steps
                .iter()
                .position(|other| *other == q)
                .unwrap_or_else(|| {
                    steps.push(q);
                    steps.len() - 1
                });
            slots.push((index, *part));
        }
        Self { steps, slots }
    }
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    fn check<'r>(&self, rows: &'r [Exchange<'_>]) -> Result<Cycle<'r>, &'static str> {
        let mut requests = Vec::new();
        let mut span_ms = 0;
        let mut replies = vec![&[][..]; self.slots.len()];
        for (i, q) in self.steps.iter().enumerate() {
            let row = rows.get(i).ok_or("truncated")?;
            if !row.follows_replies(q, &replies) {
                return Err(if q["parameters"].is_array() {
                    "parameterMismatch"
                } else {
                    "interrupted"
                });
            }
            requests.push(row.event);
            for (index, &(step, slot)) in self.slots.iter().enumerate() {
                if step != i {
                    continue;
                }
                let (delay, packet) = row.response(slot).ok_or("missingOrAmbiguousReply")?;
                span_ms = span_ms.max((row.ms - rows[0].ms).saturating_add(delay));
                if span_ms > MAX_SPAN_MS {
                    return Err("spanExceeded");
                }
                replies[index] = packet;
            }
        }
        Ok(Cycle {
            requests,
            span_ms,
            replies,
        })
    }

    pub fn scan<'r>(
        &'r self,
        rows: &'r [Exchange<'_>],
    ) -> impl Iterator<Item = Result<Cycle<'r>, &'static str>> + 'r {
        rows.iter()
            .enumerate()
            .filter(move |(_, row)| self.steps.first().is_some_and(|q| row.request_matches(q)))
            .map(move |(i, _)| self.check(&rows[i..]))
    }

    // A copied parameter must vary independently of the template. Require a
    // complete matching template run, plus three distinct observed values
    // for every substituted byte. No synthetic frames can enter this proof.
    pub fn supported_parameters(&self, traces: &[Value]) -> bool {
        let params = self
            .steps
            .iter()
            .flat_map(|q| q["parameters"].as_array().into_iter().flatten())
            .filter_map(|p| Some((p["report"].as_u64()? as usize, p["from"].as_u64()? as usize)))
            .collect::<Vec<_>>();
        let mut values = vec![std::collections::BTreeSet::new(); params.len()];
        let mut template = false;
        for t in traces {
            let rows = exchanges(t);
            for cycle in self.scan(&rows).flatten() {
                template |= cycle.requests.iter().zip(&self.steps).all(|(event, q)| {
                    rows.iter()
                        .any(|r| r.event == *event && r.request_matches(q))
                });
                for (j, &(slot, at)) in params.iter().enumerate() {
                    if let Some(&b) = cycle.replies.get(slot).and_then(|r| r.get(at)) {
                        values[j].insert(b);
                    }
                }
            }
        }
        template && !values.is_empty() && values.iter().all(|v| v.len() >= 3)
    }

    pub fn repeated(&self, traces: &[Value]) -> bool {
        let mut count = 0;
        for trace in traces {
            count += self
                .scan(&exchanges(trace))
                .filter(Result::is_ok)
                .take(2)
                .count();
            if count >= 2 {
                return true;
            }
        }
        false
    }
}
