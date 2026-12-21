//! Suggest data dependencies without exposing template bytes or deciding
//! whether a request is safe. Proof uses the strict, ordered profile replay.
use super::sequence::{Exchange, exchanges};
use super::*;
use crate::hid::custom::sequence::{Algorithm, Checksum};

fn signature<'a>(row: &Exchange<'a>) -> (&'a str, usize, u8, u8) {
    (row.kind, row.bytes.len(), row.bytes[0], row.bytes[1])
}

pub(super) fn hints(traces: &[Value]) -> Vec<Value> {
    let recordings = traces
        .iter()
        .filter_map(|t| Some((t["seq"].as_u64()?, exchanges(t))))
        .collect::<Vec<_>>();
    let mut buckets = BTreeMap::new();
    for (seq, rows) in &recordings {
        for (i, r) in rows.iter().enumerate().skip(1) {
            if r.replies.is_empty() {
                continue;
            }
            for gap in 1..=i.min(7) {
                let source = &rows[i - gap];
                if r.ms - source.ms > 1400 || source.replies.is_empty() {
                    break;
                }
                buckets
                    .entry((signature(r), gap, signature(source)))
                    .or_insert_with(Vec::new)
                    .push((*seq, source, r));
            }
        }
    }
    let mut hints = vec![];
    for ((_, gap, _), cases) in buckets {
        if cases.len() < 3 {
            continue;
        }
        let (seq, source, first) = cases[0];
        let varying = (2..first.bytes.len())
            .filter(|&i| cases.iter().any(|(_, _, q)| q.bytes[i] != first.bytes[i]))
            .take(10)
            .collect::<Vec<_>>();
        if varying.is_empty() || varying.len() > 9 {
            continue;
        }
        let mut copies = vec![];
        let mut unresolved = vec![];
        for &offset in &varying {
            let distinct = cases
                .iter()
                .map(|(_, _, q)| q.bytes[offset])
                .collect::<BTreeSet<_>>()
                .len();
            let mut options = vec![];
            if distinct >= 3 {
                for (n, (kind, _, reply)) in source.replies.iter().take(8).enumerate() {
                    for from in 1..reply.len() {
                        if reply[from] != first.bytes[offset] {
                            continue;
                        }
                        // Match a unique header, not the order in which fragments arrived.
                        if cases.iter().all(|(_, s, q)| {
                            let mut matches = s.replies.iter().filter(|(k, _, p)| {
                                k == kind && p.len() == reply.len() && p[..2] == reply[..2]
                            });
                            matches
                                .next()
                                .is_some_and(|(_, _, p)| p[from] == q.bytes[offset])
                                && matches.next().is_none()
                        }) {
                            options.push(json!({"reply":[seq,source.event+1+n],"from":from}));
                            if options.len() == 4 {
                                break;
                            }
                        }
                    }
                    if options.len() == 4 {
                        break;
                    }
                }
            }
            if options.is_empty() {
                unresolved.push(offset);
                continue;
            }
            let echoes = (1..=16)
                .filter(|&at| {
                    cases.iter().all(|(_, _, q)| {
                        q.replies
                            .iter()
                            .any(|(_, _, p)| p.get(at) == Some(&q.bytes[offset]))
                    })
                })
                .collect::<Vec<_>>();
            copies.push(
                json!({"offset":offset,"distinct":distinct,"sources":options,"echoes":echoes}),
            );
        }
        if copies.is_empty() {
            continue;
        }
        let mut checks = vec![];
        if let [offset] = unresolved.as_slice()
            && *offset == *varying.last().unwrap()
        {
            for start in 0..=varying[0].min(8) {
                for kind in [Algorithm::Sum8, Algorithm::NegSum8, Algorithm::Xor8] {
                    let c = Checksum {
                        kind,
                        start,
                        offset: *offset,
                    };
                    if cases
                        .iter()
                        .all(|(_, _, r)| c.calculate(&r.bytes) == Some(r.bytes[*offset]))
                    {
                        checks.push(json!(c));
                    }
                }
                if checks.len() >= 4 {
                    break;
                }
            }
        }
        let echoes = copies
            .iter()
            .filter_map(|c| {
                let e = c["echoes"].as_array()?;
                if e.len() != 1 {
                    return None;
                }
                Some((c["offset"].as_u64()? as usize, e[0].as_u64()? as usize))
            })
            .collect::<Vec<_>>();
        let fragments = first
            .replies
            .iter()
            .enumerate()
            .take(8)
            .filter_map(|(i, (kind, _, packet))| {
                cases
                    .iter()
                    .all(|(_, _, q)| {
                        q.replies
                            .iter()
                            .filter(|(k, _, p)| {
                                k == kind
                                    && p.len() == packet.len()
                                    && p[..2] == packet[..2]
                                    && echoes
                                        .iter()
                                        .all(|&(offset, e)| p.get(e) == Some(&q.bytes[offset]))
                            })
                            .count()
                            == 1
                    })
                    .then_some(json!([seq, first.event + i + 1]))
            })
            .collect::<Vec<_>>();
        hints.push(json!({"sourceRequest":[seq,source.event],"request":[seq,first.event],"stepsBack":gap,
            "observations":cases.len(),"copies":copies,"otherOffsets":unresolved,"checksumCandidates":checks,
            "replyHeaders":fragments,"endEvent":first.event+first.replies.len()}));
        if hints.len() == 8 {
            break;
        }
    }
    hints
}
