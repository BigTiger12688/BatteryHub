use serde_json::{Value, json};

// This client receives the same public result as MCP. It has no access to
// lab seeds, wire templates, query order, offsets or hidden controls.
pub(crate) fn solve_lab(data: &Value) -> Value {
    let analysis = &data["analysis"];
    let cycle = &analysis["cycles"][0];
    let report = &data["descriptor"]["reports"][0];
    let mut slots = Vec::new();
    let mut found = std::collections::BTreeMap::new();
    for (slot, key) in cycle["requests"].as_array().unwrap().iter().enumerate() {
        let trace = data["samples"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["seq"] == key[0])
            .unwrap();
        let index = key[1].as_u64().unwrap() as usize;
        let send = &trace["rows"][index];
        let input = &trace["rows"][index + 1];
        let mut r = json!({"type":input[1],"reportId":input[3][0],"length":report["length"],"prefix":[input[3][1]],
            "query":{"type":send[1],"bytes":send[3],"timeoutMs":400}});
        if slot == 0 {
            for field in ["vid", "pid", "usagePage", "usage"] {
                r[field] = report[field].clone()
            }
        }
        slots.push(r);
        let g = cycle["groupIndices"][slot][0].as_u64().unwrap() as usize;
        for f in analysis["groups"][g]["fields"].as_array().unwrap() {
            if f["matches"] != 1 {
                continue;
            }
            let mut pos = f["positions"][0].clone();
            pos["report"] = json!(slot);
            if f["unit"] != "flag" {
                pos["scale"] = f["unit"].clone();
                pos["min"] = json!(0);
                pos["name"] = f["name"].clone();
            }
            assert!(found.insert(f["name"].as_str().unwrap(), pos).is_none());
        }
    }
    let mut source = slots.remove(0);
    source["reports"] = json!(slots);
    let cells = ["p1", "p2"].map(|k| {
        let mut cell = found[k].clone();
        cell["charge"] = found[format!("{k}.charge").as_str()].clone();
        cell
    });
    source["batteries"] = json!(cells);
    json!({"name":"Simulated kit","kind":"other","intervalSec":30,"source":source})
}

// Infer the split value, fragment order, byte order, bars and flags solely
// from public labels and rows. No seed, hidden cases or generator access.
pub(crate) fn solve_dynamic(data: &Value) -> Value {
    let d = &data["descriptor"]["reports"][0];
    let dep = &data["analysis"]["dependencies"][0];
    let copy = &dep["copies"][0];
    let first = &data["samples"][0]["rows"];
    let init = &first[dep["sourceRequest"][1].as_u64().unwrap() as usize];
    let request = &first[dep["request"][1].as_u64().unwrap() as usize];
    let echo = copy["echoes"][0].as_u64().unwrap() as usize;
    let mut samples = vec![];
    for sample in data["samples"].as_array().unwrap() {
        let refs = sample["label"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .map(|word| {
                word.split('=')
                    .nth(1)
                    .unwrap()
                    .split(['%', '/'])
                    .next()
                    .unwrap()
                    .parse::<u16>()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let rows = sample["rows"].as_array().unwrap();
        let mut sent = None;
        for row in rows {
            if row[2] == false {
                sent = (row[1] == request[1] && row[3][1] == request[3][1]).then_some(&row[3]);
            } else if let Some(q) = sent
                && row[3][echo] == q[copy["offset"].as_u64().unwrap() as usize]
            {
                let packet = serde_json::from_value::<Vec<u8>>(row[3].clone()).unwrap();
                samples.push((refs.clone(), packet));
            }
        }
    }
    let mut ids = [samples[0].1[1], samples[1].1[1]];
    let mut pairs = vec![];
    for pair in samples.as_chunks::<2>().0 {
        let [a, b] = if pair[0].1[1] == ids[0] {
            [&pair[0].1, &pair[1].1]
        } else {
            [&pair[1].1, &pair[0].1]
        };
        pairs.push((&pair[0].0, [a, b]));
    }
    let (head, encoding, max) = (0..2)
        .flat_map(|k| {
            ["u16be", "u16le"].into_iter().flat_map(move |endian| {
                [1000, 10000, 65535]
                    .into_iter()
                    .map(move |max| (k, endian, max))
            })
        })
        .find(|&(k, endian, max)| {
            pairs.iter().all(|(refs, frags)| {
                let bytes = [*frags[k].last().unwrap(), frags[1 - k][echo + 1]];
                let value = if endian == "u16be" {
                    u16::from_be_bytes(bytes)
                } else {
                    u16::from_le_bytes(bytes)
                };
                (u32::from(value) * 100 + max / 2) / max == u32::from(refs[0])
            })
        })
        .unwrap();
    if head == 1 {
        ids.swap(0, 1)
    }
    let logical = pairs
        .iter()
        .map(|(refs, f)| {
            let mut joined = f[head].clone();
            joined.extend_from_slice(&f[1 - head][echo + 1..]);
            (refs, joined)
        })
        .collect::<Vec<_>>();
    let bars = (echo + 1..logical[0].1.len())
        .find(|&i| logical.iter().all(|(r, b)| u16::from(b[i]) == r[1]))
        .unwrap();
    let flag = |field: usize| {
        for i in echo + 1..logical[0].1.len() {
            for bit in 0..8 {
                let mask = 1u8 << bit;
                let inverted = (logical[0].1[i] & mask != 0) ^ (logical[0].0[field] != 0);
                if logical
                    .iter()
                    .all(|(r, b)| ((b[i] & mask != 0) ^ inverted) == (r[field] != 0))
                {
                    return json!({"offset":i,"mask":mask,"inverted":inverted});
                }
            }
        }
        panic!("missing flag")
    };
    let query = json!({"type":request[1],"bytes":request[3],"join":true,
        "parameters":[{"report":0,"from":copy["sources"][0]["from"],"offset":copy["offset"],"echo":echo}],"checksum":dep["checksumCandidates"][0]});
    let reports=ids.map(|id|json!({"type":"input","reportId":d["reportId"],"length":d["length"],"prefix":[id,0],"prefixMask":[255,0],"query":query}));
    json!({"kind":"other","intervalSec":30,"name":"Lab","source":{
        "type":d["type"],"reportId":d["reportId"],"length":d["length"],"vid":d["vid"],"pid":d["pid"],"usagePage":d["usagePage"],"usage":d["usage"],
        "query":{"type":init[1],"bytes":init[3],"initialize":true},"prefix":[first[1][3][1]],"reports":reports,
        "batteries":[{"name":"p1","report":1,"offset":d["length"].as_u64().unwrap()-1,"mask":65535,"min":0,"max":max,"encoding":encoding,"charge":flag(2)},
        {"name":"p2","report":1,"offset":bars,"mask":255,"min":0,"max":5,"scale":"bars","charge":flag(3)}]}})
}

// This test client only receives the public tool response.
pub(crate) fn solve_session(data: &Value) -> Value {
    let d = &data["descriptor"]["reports"][0];
    let flow = data["analysis"]["flows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["sessionParameters"][0].is_object())
        .unwrap();
    let token = &flow["sessionParameters"][0];
    let seq = &flow["counters"][0];
    let decision = &flow["branches"][0];
    let stream = &flow["fragments"][0];
    let first = &data["samples"][0]["rows"];
    let at = flow["request"][1].as_u64().unwrap() as usize;
    let req = &first[at];
    let mut other = req[3].clone();
    let pos = decision["alternate"][1].as_u64().unwrap() as usize;
    let selector = decision["selector"].as_u64().unwrap() as usize;
    other[selector] = first[pos][3][selector].clone();
    let serial = seq["offset"].as_u64().unwrap() as usize;
    let echo = seq["echoes"][0].as_u64().unwrap() as usize;
    let index = stream["index"].as_u64().unwrap() as usize;
    let base = stream["base"].as_u64().unwrap();
    let mut observations = vec![];
    let mut sends = vec![];
    for t in data["samples"].as_array().unwrap() {
        let refs = t["label"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .map(|v| {
                v.split('=')
                    .nth(1)
                    .unwrap()
                    .split(['%', '/'])
                    .next()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let rows = t["rows"].as_array().unwrap();
        for (n, row) in rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r[1] == req[1] && r[2] == false)
        {
            sends.push(&row[3]);
            let mut packets = rows[n + 1..]
                .iter()
                .take_while(|r| r[2] == true)
                .filter(|r| r[3][echo] == row[3][serial])
                .map(|r| &r[3])
                .collect::<Vec<_>>();
            packets.sort_by_key(|p| p[index].as_u64().unwrap());
            assert_eq!(packets[0][index], base);
            observations.push((refs.clone(), packets));
        }
    }
    let end = req[3].as_array().unwrap().len() - 1;
    let start = (0..end)
        .find(|&i| {
            sends.iter().all(|q| {
                q.as_array().unwrap()[i..end]
                    .iter()
                    .map(|x| x.as_u64().unwrap())
                    .sum::<u64>()
                    % 256
                    == q[end]
            })
        })
        .unwrap();
    other[end] = json!(
        other.as_array().unwrap()[start..end]
            .iter()
            .map(|x| x.as_u64().unwrap())
            .sum::<u64>()
            % 256
    );
    let len = d["length"].as_u64().unwrap() as usize;
    let (length, payload, fields) = (1..len)
        .flat_map(|n| (n + 1..len).map(move |p| (n, p)))
        .find_map(|(n, p)| {
            let joined = observations
                .iter()
                .map(|(refs, parts)| {
                    let mut flat = vec![];
                    for part in parts {
                        let size = part[n].as_u64()? as usize;
                        if size == 0 {
                            return None;
                        }
                        flat.extend_from_slice(part.as_array()?.get(p..p + size)?);
                    }
                    Some((refs, flat))
                })
                .collect::<Option<Vec<_>>>()?;
            let fields = (0..4)
                .map(|key| {
                    (0..joined[0].1.len())
                        .find(|&i| {
                            joined
                                .iter()
                                .all(|(refs, flat)| flat.get(i) == Some(&json!(refs[key])))
                        })
                        .map(|i| i + p)
                })
                .collect::<Option<Vec<_>>>()?;
            Some((n, p, fields))
        })
        .unwrap();
    let mut spec = json!({"index":index,"base":base,"length":length,"payload":payload,"minLength":fields.iter().max().unwrap()+1});
    if stream["countOffsets"][0].is_number() {
        spec["count"] = stream["countOffsets"][0].clone()
    } else {
        spec["last"] = stream["endFlags"][0]["last"].clone();
        spec["lastMask"] = stream["endFlags"][0]["lastMask"].clone()
    }
    let q = json!({"type":req[1],"bytes":req[3],"timeoutMs":400,"stream":spec,
        "branch":{"report":1,"offset":decision["previousOffset"],"equals":decision["equals"],"mask":decision["mask"],"otherwise":other},
        "parameters":[{"report":0,"from":token["fromFirstReply"][0],"offset":token["offset"],"echo":token["echoes"][0]}],
        "sequence":{"offset":serial,"echo":echo,"checksum":{"type":"sum8","start":start,"offset":end}}});
    json!({"kind":"other","intervalSec":30,"name":"Session field test","source":{
        "type":"input","reportId":d["reportId"],"length":len,"vid":d["vid"],"pid":d["pid"],"usagePage":d["usagePage"],"usage":d["usage"],
        "prefix":[first[1][3][1]],"query":{"type":first[0][1],"bytes":first[0][3],"timeoutMs":400,"initialize":true,"sessionPolls":4},
        "reports":[{"type":"input","length":len,"reportId":d["reportId"],"prefix":[first[at-1][3][1]],"query":{"type":first[at-2][1],"bytes":first[at-2][3],"timeoutMs":400}},
        {"type":"input","length":len,"reportId":d["reportId"],"prefix":[first[at+1][3][1],0,0],"prefixMask":[255,0,0],"query":q}],
        "batteries":[{"name":"p1","report":2,"offset":fields[0],"min":0,"max":100,"mask":255,"charge":{"offset":fields[2],"mask":1}},
            {"name":"p2","report":2,"offset":fields[1],"min":0,"max":5,"mask":255,"scale":"bars","charge":{"offset":fields[3],"mask":1}}]}})
}
