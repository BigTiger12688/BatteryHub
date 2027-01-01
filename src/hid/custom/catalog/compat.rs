//! The signed transport is immutable. Resolve only after signature, size and
//! digest checks. Never persist the projected document as a trusted download.
use super::*;
use crate::library_files::rule_filename;
use serde_json::value::RawValue;

pub(super) const CAPABILITIES: &[&str] = &[
    "hid.input",
    "hid.waitForSignal",
    "hid.output",
    "hid.feature",
    "hid.notification",
    "hid.radio",
    "hid.poll",
    "hid.endpoints",
    "hid.wireless",
    "hid.pipe",
    "hid.control",
    "hid.property",
    "bluetooth.gatt",
    "windows.source",
    "windows.controllerFeed",
    "protocol.replyCrc16",
    "protocol.flow",
    "protocol.blitzwave",
    "protocol.serial",
    "protocol.notify",
    "protocol.present",
    "protocol.estimate",
    "protocol.slots",
    "protocol.call",
    "protocol.register",
    "protocol.burst",
    "protocol.prime",
    "protocol.transaction",
    "battery.calibration",
    "power.idleWatch",
    "power.chargeWatch",
    "profile",
    "binding",
];

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Contract {
    revision: u32,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    requires: BTreeMap<String, u32>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    previous: Vec<Box<RawValue>>,
    #[serde(default)]
    no_fallback: bool,
}
#[derive(Clone, Default)]
pub(super) struct Index {
    pub revisions: BTreeMap<String, u32>,
    pub hashes: BTreeMap<String, String>,
    pub previous: BTreeMap<String, Arc<str>>,
    pub issues: BTreeMap<String, Value>,
    pub aliases: BTreeMap<String, Vec<String>>,
    pub declared: BTreeSet<String>,
    pub upgrades: BTreeSet<String>,
    pub withdrawn: BTreeSet<String>,
    pub archived: BTreeSet<String>,
}
impl Index {
    pub(super) fn embedded(&mut self, v: &Value, c: Contract) -> Result<()> {
        if c.requires
            .iter()
            .any(|(name, rev)| *rev > 1 || !CAPABILITIES.contains(&name.as_str()))
        {
            return Err("设备库规则版本无效".into());
        }
        let id = public_id(v, id_of(v)?);
        if (c.archived || !c.previous.is_empty())
            && c.group.is_none()
            && v.get("pair").is_none()
            && v.get("profile").is_none()
        {
            self.archived.insert(id.clone());
        }
        if !c.aliases.is_empty() {
            self.aliases.insert(id.clone(), c.aliases);
        }
        self.revisions.insert(id, c.revision);
        Ok(())
    }
    pub(super) fn diff(&self, old: &Self) -> BTreeSet<String> {
        let base = crate::library_files::behavior();
        let next = if self.hashes.is_empty() {
            base
        } else {
            &self.hashes
        };
        let before = if old.hashes.is_empty() {
            base
        } else {
            &old.hashes
        };
        next.keys()
            .chain(before.keys())
            .filter(|id| next.get(*id) != before.get(*id))
            .cloned()
            .collect()
    }
}
fn id_of(v: &Value) -> Result<&str> {
    if v.get("product").is_some() && v.get("id").is_some() {
        return Err("设备库规则标识冲突".into());
    }
    v["product"]
        .as_str()
        .or(v["id"].as_str())
        .ok_or_else(|| "设备库缺少规则标识".into())
}
fn public_id(v: &Value, id: &str) -> String {
    if v.get("profile").is_some() {
        format!("official-{id}")
    } else {
        id.to_owned()
    }
}
pub(super) fn requirements(v: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut add = |k: &str| {
        out.insert(k.to_owned());
    };
    if v.get("profile").is_some() || v.get("source").is_some() && v.get("config").is_none() {
        add("profile")
    }
    if v.get("driver").is_some() {
        add("binding")
    }
    if v.get("poll").is_some() {
        add("hid.poll")
    }
    for (field, capability) in [
        ("idleWatch", "power.idleWatch"),
        ("chargeWatch", "power.chargeWatch"),
    ] {
        if [&v["powerPolicy"], &v["profile"]["powerPolicy"]]
            .iter()
            .any(|policy| policy.get(field).is_some())
        {
            add(capability)
        }
    }
    let cfg = &v["config"];
    for (field, capability) in [
        ("notification", "hid.notification"),
        ("radio", "hid.radio"),
        ("endpoints", "hid.endpoints"),
        ("wireless", "hid.wireless"),
        ("transactions", "protocol.transaction"),
        ("calibration", "battery.calibration"),
    ] {
        if !cfg[field].is_null() {
            add(capability)
        }
    }
    // The default chargeWatch is omitted from portable rules. An independent
    // charge condition on a link frame still requires status-only handling.
    if cfg["wireless"]["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|route| {
            route["link"]["frame"]["charging"]
                .as_array()
                .is_some_and(|conditions| !conditions.is_empty())
        })
    {
        add("power.chargeWatch")
    }
    for f in cfg["flows"].as_array().into_iter().flatten() {
        add("protocol.flow");
        if f.get("waitForSignal").is_some() {
            add("hid.waitForSignal")
        }
        if !f["system"].is_null() {
            add("windows.source")
        }
        if f["system"]["transport"] == "gatt" {
            add("bluetooth.gatt")
        }
        if !f["controllerFeed"].is_null() || !f["system"]["controllerFeed"].is_null() {
            add("windows.controllerFeed")
        }
        for step in f["steps"].as_array().into_iter().flatten() {
            if !step["replyCrc16"].is_null() {
                add("protocol.replyCrc16")
            }
            match step["op"].as_str() {
                Some("blitzwave") => add("protocol.blitzwave"),
                Some("serial") => add("protocol.serial"),
                Some("notify") => add("protocol.notify"),
                Some("present") => add("protocol.present"),
                Some("estimate") => add("protocol.estimate"),
                Some("slots") => add("protocol.slots"),
                Some("call") => add("protocol.call"),
                Some("register") => add("protocol.register"),
                Some("burst") => add("protocol.burst"),
                Some("prime") => add("protocol.prime"),
                Some("input") => add("hid.input"),
                Some("output" | "setOutput") => add("hid.output"),
                Some("get" | "send" | "feature") => add("hid.feature"),
                Some("pipe") => add("hid.pipe"),
                Some("property") => add("hid.property"),
                Some("control") => add("hid.control"),
                _ => {}
            }
        }
    }
    out
}

struct Choice {
    key: String,
    id: String,
    group: String,
    revision: u32,
    raw: String,
    aliases: Vec<String>,
    missing: Vec<String>,
    previous: Vec<(u32, String)>,
    blocked: bool,
}
pub(super) fn unpack(mut value: Value) -> Result<(Contract, Value)> {
    let contract = if let Some(field) = value.as_object_mut().and_then(|o| o.remove("compat")) {
        serde_json::from_value(field).map_err(|_| "设备库规则版本无效")?
    } else {
        Contract {
            revision: 1,
            ..Default::default()
        }
    };
    if contract.revision == 0
        || contract.previous.len() > 8
        || contract.aliases.len() > 128
        || contract.aliases.iter().any(|s| !valid_label(s, 128))
        || contract
            .group
            .as_ref()
            .is_some_and(|s| !valid_label(s, 128))
        || contract.requires.len() > 64
        || contract
            .requires
            .iter()
            .any(|(k, v)| !valid_label(k, 80) || *v == 0)
        || contract.no_fallback && !contract.previous.is_empty()
    {
        return Err("设备库规则版本无效".into());
    }
    Ok((contract, value))
}
fn missing(contract: &Contract, v: &Value) -> Vec<String> {
    let mut m = contract
        .requires
        .iter()
        .filter(|(name, version)| **version > 1 || !CAPABILITIES.contains(&name.as_str()))
        .map(|(name, version)| format!("{name}@{version}"))
        .collect::<Vec<_>>();
    if !m.is_empty() {
        return m;
    }
    let Ok(entry) = serde_json::from_value::<Entry>(v.clone()) else {
        return vec!["schema".into()];
    };
    let supported = match entry {
        Entry::Adapter(mut a) if !engine::BASE.configs.contains_key(&a.id) => {
            engine::Snapshot::supports_route(
                &a.id.clone(),
                a.config.clone(),
                std::mem::take(&mut a.templates),
                a.shared.clone(),
                Some(*a),
            )
        }
        Entry::Binding(mut b) if !engine::BASE.configs.contains_key(&b.product) => {
            b.resolve().is_ok()
                && b.ids().is_ok_and(|pair| models::portable_driver(&b, pair))
                && engine::Snapshot::supports_route(
                    &b.product,
                    b.config,
                    b.templates,
                    b.shared,
                    None,
                )
        }
        _ => true,
    };
    if !supported {
        m.push("route".into())
    }
    m
}
pub(super) fn check_import(v: &mut Value) -> Result<()> {
    let (contract, row) = unpack(v.take())?;
    if !missing(&contract, &row).is_empty() {
        return Err("配置格式错误".into());
    }
    *v = row;
    Ok(())
}
pub(super) fn old_from_bundle(id: &str) -> Result<Option<String>> {
    let Some(s) = crate::library_files::original(id)? else {
        return Ok(None);
    };
    let row = choice(&s)?;
    Ok(row.previous.into_iter().next().map(|p| p.1))
}
fn choice(raw: &str) -> Result<Choice> {
    let (c, v) = unpack(serde_json::from_str(raw).map_err(|_| "设备库格式无效")?)?;
    let id = id_of(&v)?.to_owned();
    let key = public_id(&v, &id);
    let group = if let Some(g) = &c.group {
        format!("group:{g}")
    } else if let (Some((vid, _)), Some(rx)) = (models::pair(&id), v["pair"]["receiver"].as_str()) {
        format!("pair:{vid:04X}:{rx}")
    } else {
        // A decoder family can span hundreds of unrelated receivers. Only
        // a declared dependency or a hardware pair belongs in a group.
        format!("id:{id}")
    };
    let mut previous = Vec::new();
    let mut last = c.revision;
    for prior in &c.previous {
        let (p, row) = unpack(serde_json::from_str(prior.get()).map_err(|_| "设备库格式无效")?)?;
        if id_of(&row)? != id
            || public_id(&row, &id) != key
            || p.revision >= last
            || !p.previous.is_empty()
        {
            return Err("设备库历史版本冲突".into());
        }
        last = p.revision;
        if missing(&p, &row).is_empty() {
            previous.push((last, row.to_string()))
        }
    }
    Ok(Choice {
        key,
        id,
        group,
        revision: c.revision,
        missing: missing(&c, &v),
        raw: v.to_string(),
        aliases: c.aliases,
        previous,
        blocked: c.no_fallback,
    })
}

pub(super) fn project(bytes: &[u8]) -> Result<(Vec<u8>, Index, usize)> {
    if bytes.len() > crate::library_files::files::MAX_DOCUMENT {
        return Err("设备库文件过大".into());
    }
    let doc: Document = serde_json::from_slice(bytes).map_err(|_| "设备库格式无效")?;
    let mut index = Index::default();
    let mut rows = Vec::new();
    let mut names = BTreeSet::new();
    let mut groups = BTreeMap::<String, Vec<usize>>::new();
    let mut raw = Vec::new();
    let count = doc.rules.len();
    for (i, r) in doc.rules.iter().enumerate() {
        let row = choice(r.get())?;
        if r.get().contains(r#""compat""#) {
            index.declared.insert(row.id.clone());
        }
        if !names.insert(rule_filename(&row.id)?.to_ascii_lowercase()) {
            return Err("设备库规则文件名冲突".into());
        }
        groups.entry(row.group.clone()).or_default().push(i);
        raw.push(None);
        rows.push(row);
    }
    for group in groups.values() {
        let problems: BTreeSet<_> = group
            .iter()
            .flat_map(|&i| rows[i].missing.iter().cloned())
            .collect();
        let blocked = group.iter().any(|&i| rows[i].blocked);
        let fallback = !problems.is_empty();
        // Roll back a whole group to one common revision, never mix halves
        // of a receiver pair. Unchanged bundled members are still usable.
        let common = rows[group[0]].previous.iter().map(|p| p.0).find(|rev| {
            group
                .iter()
                .all(|&i| rows[i].previous.iter().any(|p| p.0 == *rev))
        });
        // An undeclared schema/route error is invalid input, not an unsupported
        // capability. Only recover it with a compatible, signed group revision.
        if common.is_none()
            && problems
                .iter()
                .any(|s| matches!(s.as_str(), "schema" | "route"))
        {
            return Err("设备库配置与接口不匹配".into());
        }
        for &i in group {
            let row = &rows[i];
            let id = &row.key;
            let previous = common.and_then(|rev| row.previous.iter().find(|p| p.0 == rev));
            let (revision, selected) = if fallback {
                let old = if blocked {
                    None
                } else if let Some((rev, s)) = previous {
                    Some((*rev, s.clone()))
                } else {
                    crate::library_files::original(&row.id)?
                        .map(|s| {
                            unpack(serde_json::from_str(&s).map_err(|_| "设备库格式无效")?)
                                .map(|(c, v)| (c.revision, v.to_string()))
                        })
                        .transpose()?
                };
                index.issues.insert(
                    id.clone(),
                    json!({"id":id,"revision":row.revision,"missing":problems,
                    "kept":old.as_ref().map(|p|p.0)}),
                );
                let Some(old) = old else {
                    if blocked {
                        index.withdrawn.insert(row.id.clone());
                    }
                    continue;
                };
                old
            } else {
                if row.group.starts_with("id:")
                    && !id.starts_with("official-")
                    && !blocked
                    && let Some((_, s)) = previous
                {
                    index.previous.insert(id.clone(), Arc::from(s.as_str()));
                }
                (row.revision, row.raw.clone())
            };
            if !row.aliases.is_empty() {
                index.aliases.insert(id.clone(), row.aliases.clone());
            }
            if revision > 1 {
                index.upgrades.insert(row.id.clone());
            }
            index.revisions.insert(id.clone(), revision);
            raw[i] = Some(selected);
        }
    }
    let header=json!({"version":doc.version,"schema":doc.schema,"updated":doc.updated,"changes":doc.changes}).to_string();
    let prefix = &header[..header.len() - 1];
    let data = format!(
        "{prefix},\"rules\":[{}]}}\n",
        raw.into_iter().flatten().collect::<Vec<_>>().join(",")
    );
    Ok((data.into_bytes(), index, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows() -> Vec<Value> {
        let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
        std::mem::take(doc["rules"].as_array_mut().unwrap())
    }
    fn sample(id: &str) -> Value {
        let mut v = rows().into_iter().find(|v| v["id"] == "1038:230A").unwrap();
        v["id"] = json!(id);
        v
    }
    fn pack(rows: Vec<Value>) -> Vec<u8> {
        serde_json::to_vec(&json!({"schema":1,"version":101,"rules":rows})).unwrap()
    }
    #[test]
    fn every_bundled_step_has_a_named_capability() {
        for row in rows() {
            for cap in requirements(&row) {
                assert!(CAPABILITIES.contains(&cap.as_str()), "{cap}");
            }
        }
    }
    #[test]
    fn idle_watch_is_declared_only_for_rules_using_the_field() {
        assert!(CAPABILITIES.contains(&"power.idleWatch"));
        let policy = json!({"mode":"adaptive","idleIntervalSec":30,"idleWatch":"events"});
        let file = json!({"powerPolicy":policy});
        assert!(requirements(&file).contains("power.idleWatch"));
        assert!(requirements(&json!({"profile":file})).contains("power.idleWatch"));
        let old = json!({"powerPolicy":{"mode":"adaptive","idleIntervalSec":30}});
        assert!(!requirements(&old).contains("power.idleWatch"));
    }
    #[test]
    fn charge_watch_is_independent_and_unknown_revisions_keep_the_prior_rule() {
        assert!(CAPABILITIES.contains(&"power.chargeWatch"));
        let old = sample("F91D:0113");
        let mut rule = old.clone();
        rule["powerPolicy"] =
            json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":"scheduled"});
        for row in [rule.clone(), json!({"profile":rule})] {
            let caps = requirements(&row);
            assert!(caps.contains("power.chargeWatch"));
            assert!(!caps.contains("power.idleWatch"));
        }
        assert!(!requirements(&old).contains("power.chargeWatch"));
        rule["compat"] = json!({"revision":2,"requires":{"power.chargeWatch":1},"previous":[old]});
        let (_, index, _) = project(&pack(vec![rule.clone()])).unwrap();
        assert_eq!(index.revisions["F91D:0113"], 2);
        assert!(index.issues.is_empty());

        rule["compat"]["requires"]["power.chargeWatch"] = json!(2);
        let (data, index, _) = project(&pack(vec![rule])).unwrap();
        assert_eq!(
            index.issues["F91D:0113"]["missing"][0],
            "power.chargeWatch@2"
        );
        assert_eq!(index.revisions["F91D:0113"], 1);
        assert_eq!(
            serde_json::from_slice::<Value>(&data).unwrap()["rules"][0],
            old
        );
    }
    #[test]
    fn link_charge_conditions_require_charge_watch_even_with_the_default_policy() {
        let mut row = json!({
            "templates":{"gauge":{"frames":[{"charging":[[4,1]]}]}},
            "config":{"wireless":{"routes":[{},{"link":{"frame":{"charging":[]}}}]}}
        });
        let mut expected = BTreeSet::from(["hid.wireless".to_owned()]);
        assert_eq!(requirements(&row), expected);
        row["config"]["wireless"]["routes"][1]["link"]["frame"]["charging"] = json!([[4, 1]]);
        expected.insert("power.chargeWatch".into());
        assert_eq!(requirements(&row), expected);
        row["powerPolicy"] = json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":"auto"});
        assert_eq!(requirements(&row), expected);
    }
    #[test]
    fn waiting_for_signal_is_a_separate_receiver_capability() {
        let mut rule = rows().into_iter().find(|v| v["id"] == "2E50:0035").unwrap();
        assert!(requirements(&rule).contains("hid.waitForSignal"));
        rule["config"]["flows"][0]
            .as_object_mut()
            .unwrap()
            .remove("waitForSignal");
        assert!(!requirements(&rule).contains("hid.waitForSignal"));
        assert!(requirements(&rule).contains("hid.input"));
    }
    #[test]
    fn one_unknown_operation_does_not_discard_unrelated_changes() {
        let mut all = rows();
        let mut x = sample("F91D:0001");
        x["compat"] = json!({"revision":1,"requires":{"hid.input":1},"aliases":["Example Device"]});
        let mut y = sample("F91D:0002");
        y["compat"] = json!({"revision":1,"requires":{"future.transport":2}});
        y["config"]["future"] = json!({"command":[7]});
        all.extend([x, y]);
        let signed = all.len();
        let data = Prepared::parse(&pack(all)).unwrap();
        assert_eq!(data.signed_count(), signed);
        assert_eq!(data.count(), signed - 1);
        let index = &data.0.1.compatibility;
        assert_eq!(
            index.issues["F91D:0002"]["missing"][0],
            "future.transport@2"
        );
        assert_eq!(index.aliases["F91D:0001"], ["Example Device"]);
        assert_eq!(
            index.diff(&Index::default()),
            BTreeSet::from(["F91D:0001".into()])
        );
    }
    #[test]
    fn same_binary_can_recover_a_group_without_mixing_revisions() {
        let mut a = sample("F91D:0101");
        let mut b = sample("F91D:0102");
        let old_a = a.clone();
        let old_b = b.clone();
        a["compat"] = json!({"revision":2,"previous":[old_a],"group":"demo"});
        b["compat"] = json!({"revision":2,"previous":[old_b],"group":"demo"});
        a["name"] = json!("new");
        b["name"] = json!("new");
        b["config"]["unknownField"] = json!(1);
        let (_, index, _) = project(&pack(vec![a.clone(), b.clone()])).unwrap();
        assert_eq!(index.issues.len(), 2);
        assert_eq!(index.revisions["F91D:0101"], 1);
        b["config"].as_object_mut().unwrap().remove("unknownField");
        let (_, index, _) = project(&pack(vec![a, b])).unwrap();
        assert_eq!(index.revisions["F91D:0101"], 2);
        assert!(index.issues.is_empty());
        assert!(index.previous.is_empty());
    }
    #[test]
    fn fallback_is_authenticated_by_the_package_and_cannot_claim_another_identity() {
        let mut a = sample("F91D:0001");
        a["compat"] = json!({"revision":2,"previous":[sample("F91D:0001")]});
        let (_, index, _) = project(&pack(vec![a.clone()])).unwrap();
        assert!(index.previous.contains_key("F91D:0001"));
        a["compat"]["previous"][0]["id"] = json!("F91D:0002");
        assert!(project(&pack(vec![a.clone()])).is_err());
        a["compat"] = json!({"revision":2,"noFallback":true,"requires":{"hid.notification":2}});
        let (_, index, _) = project(&pack(vec![a.clone()])).unwrap();
        assert!(index.withdrawn.contains("F91D:0001"));
        assert!(project(&pack(vec![a.clone(), a])).is_err());
    }
    #[test]
    fn decoder_name_does_not_create_dependencies_between_unrelated_receivers() {
        let mut a = sample("F91D:0111");
        let mut b = sample("F91D:0112");
        a["shared"] = json!("same");
        b["shared"] = json!("same");
        b["compat"] = json!({"revision":1,"requires":{"other.future":2}});
        let (_, index, _) = project(&pack(vec![a, b])).unwrap();
        assert!(index.revisions.contains_key("F91D:0111"));
        assert_eq!(index.issues.len(), 1);
    }
    #[test]
    fn unrelated_supplier_needs_a_complete_route_and_an_explicit_contract() {
        let mut all = rows();
        let mut r = all
            .iter()
            .find(|r| r["product"] == "342D:E479")
            .unwrap()
            .clone();
        r["product"] = json!("1234:BEEF");
        r["compat"] = json!({"revision":1,"requires":{"binding":1,"hid.endpoints":1}});
        r["config"]["endpoints"][0]["interface"] = json!(2);
        r["driver"]["interface"] = json!(2);
        all.push(r);
        let snapshot = Prepared::parse(&pack(all)).unwrap();
        assert!(snapshot.0.1.models.contains_key(&(0x1234, 0xbeef)));
    }
}
