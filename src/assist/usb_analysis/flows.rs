//! Session leads from observed requests, never authorization to send them.
use super::sequence::exchanges;
use super::*;

pub(super) fn hints(traces: &[Value]) -> Vec<Value> {
    let recordings = traces
        .iter()
        .filter_map(|t| Some((t["seq"].as_u64()?, exchanges(t))))
        .collect::<Vec<_>>();
    let mut groups = BTreeMap::new();
    for (seq, rows) in &recordings {
        for (i, row) in rows.iter().enumerate() {
            if row.replies.is_empty() {
                continue;
            }
            groups
                .entry((row.kind, row.bytes[0], row.bytes.len()))
                .or_insert_with(Vec::new)
                .push((*seq, rows, i, row));
        }
    }
    let mut out = vec![];
    for group in groups.values().filter(|g| g.len() >= 3) {
        let (seq, _, _, first) = group[0];
        let mut counters = vec![];
        let mut tokens = vec![];
        for at in 2..first.bytes.len() {
            let distinct = group
                .iter()
                .map(|(_, _, _, r)| r.bytes[at])
                .collect::<BTreeSet<_>>()
                .len();
            if distinct < 3 {
                continue;
            }
            let echoes = (1..=16)
                .filter(|&pos| {
                    group.iter().all(|(_, _, _, r)| {
                        r.replies
                            .iter()
                            .any(|(_, _, p)| p.get(pos) == Some(&r.bytes[at]))
                    })
                })
                .take(3)
                .collect::<Vec<_>>();
            if !echoes.is_empty()
                && (group.windows(3).any(|w| w[0].0 == w[2].0)
                    || group.windows(2).filter(|w| w[0].0 == w[1].0).count() >= 2)
                && group.windows(2).all(|w| {
                    w[0].0 != w[1].0 || w[0].3.bytes[at].wrapping_add(1) == w[1].3.bytes[at]
                })
            {
                counters.push(json!({"offset":at,"echoes":echoes}));
            }
            if group
                .iter()
                .all(|(_, rows, i, _)| *i > 0 && !rows[0].replies.is_empty())
                && group.windows(2).any(|w| w[0].0 == w[1].0)
            {
                let from = (1..group[0].1[0].replies[0].2.len())
                    .filter(|&pos| {
                        group.iter().all(|(_, rows, _, r)| {
                            rows[0].replies[0].2.get(pos) == Some(&r.bytes[at])
                        })
                    })
                    .take(3)
                    .collect::<Vec<_>>();
                if !from.is_empty() {
                    tokens.push(json!({"fromFirstReply":from,"offset":at,"echoes":echoes}));
                }
            }
            if tokens.len() + counters.len() >= 8 {
                break;
            }
        }
        let mut branches = vec![];
        // A selector can be a subcommand or a page after a constant vendor header.
        for selector in 1..first.bytes.len() {
            let types = group
                .iter()
                .map(|(_, _, _, r)| r.bytes[selector])
                .collect::<BTreeSet<_>>();
            if types.len() == 2
                && types.iter().all(|&code| {
                    group
                        .iter()
                        .filter(|(_, _, _, r)| r.bytes[selector] == code)
                        .count()
                        >= 2
                })
                && group
                    .iter()
                    .all(|(_, rows, i, _)| *i > 0 && rows[i - 1].replies.len() == 1)
            {
                let (_, rows, i, _) = group[0];
                let prev = &rows[i - 1].replies[0].2;
                'fields: for (pos, _) in prev.iter().enumerate().skip(1) {
                    for bit in 0..8 {
                        let mask = 1u8 << bit;
                        let equals = prev[pos] & mask;
                        if group.iter().all(|(_, rows, i, r)| {
                            rows[i - 1].replies[0].2.get(pos).is_some_and(|b| {
                                (b & mask == equals) == (r.bytes[selector] == first.bytes[selector])
                            })
                        }) {
                            let other = group
                                .iter()
                                .find(|(_, _, _, r)| r.bytes[selector] != first.bytes[selector])
                                .unwrap();
                            branches.push(json!({"selector":selector,"previousOffset":pos,"mask":mask,"equals":equals,"alternate":[other.0,other.3.event]}));
                            if branches.len() >= 4 {
                                break 'fields;
                            }
                        }
                    }
                }
            }
            if branches.len() >= 4 {
                break;
            }
        }
        let mut fragments = vec![];
        let echo = counters.first().and_then(|c| {
            Some((
                c["offset"].as_u64()? as usize,
                c["echoes"][0].as_u64()? as usize,
            ))
        });
        let packets = group
            .iter()
            .map(|(_, _, _, r)| {
                r.replies
                    .iter()
                    .filter(|(_, _, p)| echo.is_none_or(|(at, e)| p.get(e) == Some(&r.bytes[at])))
                    .map(|(_, _, p)| p)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let lengths = (1..first.replies[0].2.len().min(32))
            .filter_map(|at| {
                let mut values = BTreeSet::new();
                let mut latest = usize::MAX;
                for p in packets.iter().flatten() {
                    let size = usize::from(*p.get(at)?);
                    if size == 0 {
                        return None;
                    }
                    latest = latest.min(p.len().checked_sub(size)?);
                    values.insert(size);
                }
                (values.len() > 1 && latest > at)
                    .then(|| json!({"length":at,"maxPayloadOffset":latest}))
            })
            .take(6)
            .collect::<Vec<_>>();
        if packets.iter().any(|v| v.len() > 1)
            && packets.iter().all(|v| !v.is_empty() && v.len() <= 32)
        {
            for index in 1..first.replies[0].2.len().min(32) {
                for base in [0u8, 1] {
                    if packets.iter().all(|v| {
                        let indices = v
                            .iter()
                            .filter_map(|p| p.get(index).copied())
                            .collect::<BTreeSet<_>>();
                        indices.len() == v.len()
                            && indices.into_iter().eq(base..base + v.len() as u8)
                    }) {
                        let counts = (1..first.replies[0].2.len().min(32))
                            .filter(|&at| {
                                packets
                                    .iter()
                                    .all(|v| v.iter().all(|p| p.get(at) == Some(&(v.len() as u8))))
                            })
                            .take(4)
                            .collect::<Vec<_>>();
                        let mut last = vec![];
                        for at in 1..first.replies[0].2.len().min(32) {
                            if at == index {
                                continue;
                            }
                            for bit in 0..8 {
                                let m = 1u8 << bit;
                                if packets.iter().all(|v| {
                                    v.iter().all(|p| {
                                        p.get(at).is_some_and(|x| {
                                            (x & m != 0) == (p[index] - base + 1 == v.len() as u8)
                                        })
                                    })
                                }) {
                                    last.push(json!({"last":at,"lastMask":m}));
                                }
                            }
                        }
                        last.truncate(4);
                        fragments.push(json!({"index":index,"base":base,"countOffsets":counts,"endFlags":last}));
                    }
                }
                if fragments.len() >= 3 {
                    break;
                }
            }
        }
        if !tokens.is_empty()
            || !counters.is_empty()
            || !fragments.is_empty()
            || !branches.is_empty()
            || (!lengths.is_empty() && group.iter().all(|(_, _, _, r)| r.bytes == first.bytes))
        {
            out.push(json!({"request":[seq,first.event],"observations":group.len(),"sessionParameters":tokens,
                "lengthCandidates":lengths,"counters":counters,"branches":branches,"fragments":fragments}));
        }
        if out.len() == 6 {
            break;
        }
    }
    out
}
