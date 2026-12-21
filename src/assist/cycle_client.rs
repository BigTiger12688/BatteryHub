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
