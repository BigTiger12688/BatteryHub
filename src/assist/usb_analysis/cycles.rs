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

pub(in crate::assist) struct Cycle {
    pub requests: Vec<usize>,
    pub span_ms: u64,
    pub replies: Vec<Vec<u8>>,
    pub resumed: bool,
    pub branches: Vec<Option<bool>>,
    serials: Vec<Option<u8>>,
    template: bool,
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

    fn check(
        &self,
        rows: &[Exchange<'_>],
        prior: Option<&[u8]>,
        round: u64,
    ) -> Result<Cycle, &'static str> {
        let resumed = prior.is_some();
        let skip = usize::from(resumed);
        let mut requests = vec![];
        let mut span_ms = 0;
        let mut replies = vec![Vec::new(); self.slots.len()];
        if let Some(ack) = prior {
            replies[0] = ack.to_vec()
        }
        let mut branches = vec![None; self.len()];
        let mut serials = vec![None; self.len()];
        let mut template = true;
        for (i, q) in self.steps.iter().enumerate().skip(skip) {
            let row = rows.get(i - skip).ok_or("truncated")?;
            let Some((branch, serial)) = row.follows_replies(q, &replies) else {
                return Err(if q["branch"].is_object() {
                    "branchOrParameterMismatch"
                } else if q["parameters"].is_array() {
                    "parameterMismatch"
                } else {
                    "interrupted"
                });
            };
            if self.steps[0]["sessionPolls"].is_number()
                && let Some(value) = serial
            {
                let at = q["sequence"]["offset"].as_u64().unwrap() as usize;
                if value != (q["bytes"][at].as_u64().unwrap() as u8).wrapping_add(round as u8) {
                    return Err("serialMismatch");
                }
            }
            branches[i] = branch;
            serials[i] = serial;
            template &= q["bytes"] == json!(row.bytes);
            requests.push(row.event);
            for (index, &(step, slot)) in self.slots.iter().enumerate() {
                if step != i {
                    continue;
                }
                let (delay, packet) = row.response(slot).ok_or(if q["stream"].is_object() {
                    "fragmentMismatch"
                } else {
                    "missingOrAmbiguousReply"
                })?;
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
            resumed,
            branches,
            serials,
            template,
        })
    }

    pub fn scan(&self, rows: &[Exchange<'_>]) -> impl Iterator<Item = Result<Cycle, &'static str>> {
        let mut results = vec![];
        let Some(first) = self.steps.first() else {
            return results.into_iter();
        };
        let limit = first["sessionPolls"].as_u64().unwrap_or(1);
        let mut ack: Option<Vec<u8>> = None;
        let mut round = 0;
        let mut i = 0;
        while i < rows.len() {
            let start = rows[i].request_matches(first);
            if start {
                ack = None;
                round = 0;
            }
            if ack.is_none() && !start {
                i += 1;
                continue;
            }
            let item = self.check(&rows[i..], ack.as_deref(), round);
            match &item {
                Ok(c) => {
                    i += c.requests.len();
                    round += 1;
                    ack = (round < limit).then(|| c.replies[0].clone());
                }
                Err(_) => {
                    i += 1;
                    ack = None;
                    round = 0;
                }
            }
            results.push(item);
        }
        results.into_iter()
    }

    // Check every conditional path and counter on complete polls. A
    // continuation in another trace cannot prove a session or sequence.
    pub fn supported_flow(&self, traces: &[Value]) -> bool {
        let mut branches = vec![[0usize; 2]; self.len()];
        let short = self.steps[0]["sessionPolls"] == 2;
        let mut pairs = 0;
        let mut has_run = false;
        let mut resumed = false;
        let mut template = false;
        let mut total = 0;
        for t in traces {
            let rows = exchanges(t);
            let mut last: Option<Vec<Option<u8>>> = None;
            let mut run = 0;
            for result in self.scan(&rows) {
                let Ok(c) = result else {
                    last = None;
                    run = 0;
                    continue;
                };
                template |= c.template;
                resumed |= c.resumed;
                total += 1;
                for (i, value) in c.branches.iter().enumerate() {
                    if let Some(v) = value {
                        branches[i][usize::from(*v)] += 1
                    }
                }
                let continues = last.as_ref().is_some_and(|s| {
                    s.iter()
                        .zip(&c.serials)
                        .all(|(a, b)| a.map(|n| n.wrapping_add(1)) == *b)
                });
                run = if continues { run + 1 } else { 1 };
                if short && c.resumed && continues {
                    pairs += 1;
                }
                has_run |= if short { pairs >= 2 } else { run >= 3 };
                last = Some(c.serials);
            }
        }
        template
            && total >= 2
            && self.steps.iter().enumerate().all(|(i, q)| {
                (!q["branch"].is_object() || branches[i].iter().all(|&n| n >= 2))
                    && (!q["sequence"].is_object() || has_run)
                    && (!q["sessionPolls"].is_number() || resumed)
            })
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
                template |= cycle.template;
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
