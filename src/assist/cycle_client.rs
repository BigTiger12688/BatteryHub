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
    for pair in samples.chunks_exact(2) {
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
