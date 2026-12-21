//! A candidate is three consecutive host requests in one capture, each
//! followed by a timely response echoing the incremented serial.
use super::*;
use crate::hid::custom::flow;
use crate::hid::custom::sequence::{Algorithm, Checksum, Parameter, Sequence, echoes};

pub(in crate::assist) struct Exchange<'a> {
    pub(in crate::assist) event: usize,
    pub(super) ms: u64,
    pub(super) kind: &'a str,
    pub(super) bytes: Vec<u8>,
    pub(super) replies: Vec<(&'a str, u64, Vec<u8>)>,
}

fn packet(e: &Value) -> Option<Vec<u8>> {
    let bytes = e["hex"]
        .as_str()?
        .split_ascii_whitespace()
        .map(|b| u8::from_str_radix(b, 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (2..=256).contains(&bytes.len()).then_some(bytes)
}

pub(in crate::assist) fn exchanges(trace: &Value) -> Vec<Exchange<'_>> {
    let mut rows = vec![];
    let mut start = None;
    let mut previous = 0;
    for (event, e) in trace["events"].as_array().into_iter().flatten().enumerate() {
        let (Some(ms), Some(kind), Some(bytes)) = (e["ms"].as_u64(), e["kind"].as_str(), packet(e))
        else {
            return vec![];
        };
        if ms < previous || !e["incoming"].is_boolean() {
            return vec![];
        }
        previous = ms;
        if e["incoming"] == false {
            start = Some(ms);
            rows.push(Exchange {
                event,
                ms,
                kind,
                bytes,
                replies: vec![],
            });
        } else if e["incoming"] == true
            && let Some(delay) = start.and_then(|at| ms.checked_sub(at))
            && delay <= 1000
            && let Some(row) = rows.last_mut()
        {
            row.replies.push((kind, delay, bytes));
        }
    }
    rows
}

fn follows(rows: &[Exchange<'_>], rule: Sequence) -> bool {
    let seed = &rows[0].bytes;
    rows.iter().enumerate().all(|(i, row)| {
        row.kind == rows[0].kind
            && rule
                .frame(seed, seed[rule.offset].wrapping_add(i as u8))
                .as_ref()
                == Some(&row.bytes)
    })
}

impl Exchange<'_> {
    pub(in crate::assist) fn request_matches(&self, q: &Value) -> bool {
        if q["type"] != self.kind {
            return false;
        }
        if q["sequence"].is_null() {
            return q["bytes"] == json!(self.bytes);
        }
        let (Ok(seq), Ok(seed)) = (
            serde_json::from_value::<Sequence>(q["sequence"].clone()),
            serde_json::from_value::<Vec<u8>>(q["bytes"].clone()),
        ) else {
            return false;
        };
        self.bytes
            .get(seq.offset)
            .is_some_and(|&value| seq.frame(&seed, value).as_ref() == Some(&self.bytes))
    }

    pub(super) fn follows_replies(
        &self,
        q: &Value,
        replies: &[Vec<u8>],
    ) -> Option<(Option<bool>, Option<u8>)> {
        if q["type"] != self.kind {
            return None;
        }
        let params = q
            .get("parameters")
            .map(|v| serde_json::from_value::<Vec<Parameter>>(v.clone()))
            .transpose()
            .ok()?
            .unwrap_or_default();
        let bytes: Vec<u8> = serde_json::from_value(q["bytes"].clone()).ok()?;
        let checksum = serde_json::from_value(q["checksum"].clone()).ok()?;
        let branch: Option<flow::Branch> = serde_json::from_value(q["branch"].clone()).ok()?;
        let sequence: Option<Sequence> = serde_json::from_value(q["sequence"].clone()).ok()?;
        let serial = sequence.and_then(|s| self.bytes.get(s.offset).copied());
        let sent = flow::request(
            &bytes,
            branch.as_ref(),
            &params,
            sequence,
            serial,
            checksum,
            replies,
        )?;
        (sent == self.bytes).then(|| (branch.and_then(|b| b.primary(replies)), serial))
    }

    // Each requested reply must come from the same command instance. Multiple
    // matching but different replies need a stronger discriminator.
    pub(super) fn response(&self, part: &Value) -> Option<(u64, Vec<u8>)> {
        let q = &part["query"];
        let params = q
            .get("parameters")
            .map(|v| serde_json::from_value::<Vec<Parameter>>(v.clone()))
            .transpose()
            .ok()?
            .unwrap_or_default();
        let prefix = serde_json::from_value::<Vec<u8>>(part["prefix"].clone()).ok()?;
        let mask = match part.get("prefixMask") {
            Some(m) => serde_json::from_value::<Vec<u8>>(m.clone()).ok()?,
            None => vec![],
        };
        let sequence = q
            .get("sequence")
            .map(|v| serde_json::from_value::<Sequence>(v.clone()))
            .transpose()
            .ok()?;
        let stream: Option<flow::Stream> = serde_json::from_value(q["stream"].clone()).ok()?;
        let mut replies = self.replies.iter().filter(|(kind, delay, data)| {
            part["type"] == *kind
                && *delay <= q["timeoutMs"].as_u64().unwrap_or(500)
                && (part["length"] == data.len()
                    || (stream.is_some()
                        && data.len() <= part["length"].as_u64().unwrap_or_default() as usize))
                && part["reportId"] == data[0]
                && echoes(&params, &self.bytes, data)
                && sequence.is_none_or(|seq| data.get(seq.echo) == self.bytes.get(seq.offset))
                && crate::hid::custom::prefix_matches(&data[1..], &prefix, &mask)
        });
        if let Some(s) = stream {
            let mut fragments = flow::Fragments::default();
            let mut end = 0;
            for (_, delay, data) in replies {
                fragments.push(s, data)?;
                end = *delay;
            }
            return Some((end, fragments.finish(s)?));
        }
        let (_, delay, first) = replies.next()?;
        replies
            .all(|r| &r.2 == first)
            .then(|| (*delay, first.clone()))
    }
}

pub(in crate::assist) fn supported(traces: &[Value], parts: &[&Value]) -> bool {
    let Some(part) = parts.first() else {
        return false;
    };
    let q = &part["query"];
    let complete = |row: &Exchange<'_>| {
        row.request_matches(q) && parts.iter().all(|p| row.response(p).is_some())
    };
    if q["sequence"].is_null() {
        return traces
            .iter()
            .flat_map(exchanges)
            .filter(complete)
            .take(2)
            .count()
            == 2;
    }
    let (Ok(seq), Ok(seed)) = (
        serde_json::from_value::<Sequence>(q["sequence"].clone()),
        serde_json::from_value::<Vec<u8>>(q["bytes"].clone()),
    ) else {
        return false;
    };
    parts.iter().all(|p| {
        serde_json::from_value::<Vec<u8>>(p["prefixMask"].clone())
            .is_ok_and(|m| seq.valid(&seed, &m))
    }) && traces.iter().any(|t| {
        exchanges(t)
            .windows(3)
            .any(|rows| rows[0].bytes == seed && follows(rows, seq) && rows.iter().all(complete))
    })
}

pub(super) fn hints(traces: &[Value]) -> Vec<Value> {
    let mut hints = vec![];
    for trace in traces {
        let exchanges = exchanges(trace);
        for rows in exchanges.windows(3) {
            let first = &rows[0];
            let bytes = &first.bytes;
            if rows.iter().any(|r| {
                r.kind != first.kind || r.bytes.len() != bytes.len() || r.bytes[..2] != bytes[..2]
            }) {
                continue;
            }
            let changes = (2..bytes.len())
                .filter(|&at| rows.iter().any(|r| r.bytes[at] != bytes[at]))
                .take(3)
                .collect::<Vec<_>>();
            if !(1..=2).contains(&changes.len()) {
                continue;
            }
            let offset = changes[0];
            if rows[1].bytes[offset] != bytes[offset].wrapping_add(1) {
                continue;
            }
            for (kind, _, reply) in &first.replies {
                for echo in 1..=16.min(reply.len().saturating_sub(2)) {
                    if !rows.iter().all(|r| {
                        r.replies.iter().any(|(k, _, b)| {
                            k == kind
                                && b.len() == reply.len()
                                && b[0] == reply[0]
                                && b[echo] == r.bytes[offset]
                        })
                    }) {
                        continue;
                    }
                    let mut options = vec![None];
                    if let Some(&dest) = changes.get(1) {
                        options.clear();
                        for start in [0, 1] {
                            for kind in [Algorithm::Sum8, Algorithm::NegSum8, Algorithm::Xor8] {
                                let c = Checksum {
                                    kind,
                                    start,
                                    offset: dest,
                                };
                                if c.calculate(bytes) == Some(bytes[dest]) {
                                    options.push(Some(c))
                                }
                            }
                        }
                    }
                    for checksum in options {
                        let rule = Sequence {
                            offset,
                            echo,
                            checksum,
                        };
                        if follows(rows, rule) {
                            let seq = json!(rule);
                            if hints.iter().any(|h: &Value| {
                                h["sequence"] == seq
                                    && h["reportId"] == reply[0]
                                    && h["kind"] == *kind
                                    && h["requestId"] == bytes[0]
                            }) {
                                continue;
                            }
                            hints.push(json!({"sequence":seq,"kind":kind,"reportId":reply[0],"requestId":bytes[0],
                              "trace":trace["seq"],"requests":rows.iter().map(|r|r.event).collect::<Vec<_>>()}));
                            if hints.len() == 8 {
                                return hints;
                            }
                        }
                    }
                }
            }
        }
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_three_consecutive_paired_echoes_and_exact_command_bytes() {
        let part = json!({"type":"input","reportId":2,"length":4,"prefix":[161,0],"prefixMask":[255,0],
            "query":{"type":"output","bytes":[7,32,254,222],"sequence":{"offset":2,"echo":2,
               "checksum":{"type":"xor8","start":1,"offset":3}}}});
        let trace = json!({"seq":2,"events":[
           {"ms":0,"incoming":false,"kind":"output","hex":"07 20 FE DE"},
           {"ms":9,"incoming":true,"kind":"input","hex":"02 A1 FE 4A"},
           {"ms":100,"incoming":false,"kind":"output","hex":"07 20 FF DF"},
           {"ms":109,"incoming":true,"kind":"input","hex":"02 A1 FF 49"},
           {"ms":200,"incoming":false,"kind":"output","hex":"07 20 00 20"},
           {"ms":209,"incoming":true,"kind":"input","hex":"02 A1 00 48"}
        ]});
        let rows = std::slice::from_ref(&trace);
        assert!(supported(rows, &[&part]));
        assert!(
            hints(rows)
                .iter()
                .any(|v| v["sequence"] == part["query"]["sequence"])
        );
        for (i, bad) in [
            (2, "07 20 FF 00"),
            (2, "07 21 FF DE"),
            (3, "02 A1 FE 49"),
            (5, "02 A2 00 48"),
        ] {
            let mut t = trace.clone();
            t["events"][i]["hex"] = json!(bad);
            assert!(!supported(&[t], &[&part]));
        }
        let mut short = trace;
        short["events"].as_array_mut().unwrap().truncate(4);
        assert!(!supported(&[short.clone(), short], &[&part]));
    }
}
