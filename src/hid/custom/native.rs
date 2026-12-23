//! The local library is an overlay. An imported rule can customize an
//! installed binding, never retarget a native protocol to arbitrary hardware.
use super::*;
use crate::{
    DeviceIcon,
    hid::{engine as library, models::Wire},
};
use std::sync::{LazyLock, RwLock};

const FILE: &str = "library-overrides.json";
pub(crate) fn engine(pair: Product) -> Option<String> {
    library::snapshot()
        .adapters
        .get(&library::key(pair))
        .map(|a| a.adapter.clone())
}
pub(crate) fn registered(pair: Product) -> bool {
    library::snapshot()
        .adapters
        .contains_key(&library::key(pair))
}
pub(in crate::hid) fn options(id: &str) -> Option<library::Config> {
    CHANGES.read().ok()?.as_ref().ok()?.get(id)?.config.clone()
}
pub(in crate::hid) fn report(id: &str, k: &str) -> Option<Wire> {
    CHANGES
        .read()
        .ok()?
        .as_ref()
        .ok()?
        .get(id)?
        .templates
        .get(k)
        .cloned()
}

pub(crate) fn binding((v, p): Product) -> String {
    if !registered((v, p)) && super::super::models::lookup(v, p).is_none() {
        let family = format!("{v:04X}:*");
        if library::snapshot().adapters.contains_key(&family) {
            return family;
        }
    }
    format!("{v:04X}:{p:04X}")
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
struct Patch {
    name: Option<String>,
    icon: Option<DeviceIcon>,
    deleted: bool,
    config: Option<library::Config>,
    templates: BTreeMap<String, Wire>,
}

type Changes = BTreeMap<String, Patch>;
static CHANGES: LazyLock<RwLock<Result<Changes>>> = LazyLock::new(|| RwLock::new(load()));
fn load() -> Result<Changes> {
    let path = crate::monitor::data_dir().join(FILE);
    match fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Changes::new()),
        Err(e) => Err(e.to_string()),
        Ok(file) => serde_json::from_reader(file.take(1024 * 1024)).map_err(|e| e.to_string()),
    }
}
pub(crate) fn deleted(id: &str) -> bool {
    CHANGES
        .read()
        .ok()
        .and_then(|c| c.as_ref().ok()?.get(id).map(|p| p.deleted))
        .unwrap_or(false)
}
pub(crate) fn disabled(pair: Product) -> bool {
    if CHANGES
        .read()
        .is_ok_and(|c| c.as_ref().is_ok_and(|m| m.is_empty()))
    {
        return false;
    }
    deleted(&binding(pair))
}

pub fn rule_id(d: &Device) -> Option<&str> {
    if let Some(id) = d.key.strip_prefix("custom:") {
        return id.starts_with("official-").then_some(id);
    }
    if let Some(id) = &d.library_id {
        return Some(id);
    }
    let id = d.key.split(':').next()?;
    library::snapshot().adapters.contains_key(id).then_some(id)
}
pub fn visible(d: &Device) -> bool {
    !rule_id(d).is_some_and(deleted)
}

pub fn apply(d: &mut Device) {
    if let Some((name, icon)) = d.library_base.take() {
        d.name = name;
        d.icon = icon;
    }
    if let Some(previous) = d.library_grace_base.take() {
        d.grace_sec = previous;
    }
    let Some(id) = rule_id(d) else { return };
    if let Some(sec) = library::config(id).grace_sec {
        d.library_grace_base = Some(d.grace_sec);
        d.grace_sec = sec;
    }
    let Some(id) = rule_id(d) else { return };
    let changes = CHANGES.read().unwrap_or_else(|e| e.into_inner());
    let Some(patch) = changes.as_ref().ok().and_then(|m| m.get(id)) else {
        return;
    };
    if patch.name.is_some() || patch.icon.is_some() {
        d.library_base = Some((d.name.clone(), d.icon));
    }
    if let Some(name) = &patch.name {
        d.name.clone_from(name)
    }
    if let Some(icon) = patch.icon {
        d.icon = Some(icon)
    }
}

fn rows() -> Result<Vec<Value>> {
    let mut info = catalog::info()?;
    let Value::Array(mut rows) = info["rows"].take() else {
        return Err("设备库规则不存在".into());
    };
    for row in &mut rows {
        if !row["id"].is_string() {
            row["id"] = row["product"].clone();
        }
        if !row["engine"].is_string() {
            row["engine"] = "HID".into();
        }
    }
    let snapshot = library::snapshot();
    let changes = CHANGES.read().map_err(|e| e.to_string())?;
    let map = changes.as_ref().map_err(Clone::clone)?;
    for row in &mut rows {
        let cfg = snapshot.configs.get(row["id"].as_str().unwrap());
        row["defaultIcon"] = json!(cfg.and_then(|c| c.icon));
        row["formats"] = json!(cfg.map(|c| c.reports.len()).unwrap_or_default());
        row["baseName"] = row["name"].clone();
        if let Some(p) = map.get(row["id"].as_str().unwrap()) {
            if let Some(n) = &p.name {
                row["name"] = n.clone().into()
            }
            row["icon"] = json!(p.icon);
            row["deleted"] = p.deleted.into();
            row["edited"] = (p.name.is_some()
                || p.icon.is_some()
                || p.config.is_some()
                || !p.templates.is_empty())
            .into();
        }
    }
    Ok(rows)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Portable {
    batteryhub_rule: u8,
    id: String,
    engine: String,
    name: String,
    icon: Option<DeviceIcon>,
    #[serde(default)]
    config: Option<library::Config>,
    #[serde(default)]
    templates: BTreeMap<String, Wire>,
    #[serde(default)]
    source: Option<Value>,
}
fn source(id: &str) -> Option<Value> {
    let s = library::snapshot();
    if let Some(a) = s.adapters.get(id) {
        return Some(
            json!({"adapter":a.adapter,"shared":a.shared,"pair":a.pair,"channels":a.channels}),
        );
    }
    let (v, p) = id.split_once(':')?;
    let b = crate::hid::models::lookup(
        u16::from_str_radix(v, 16).ok()?,
        u16::from_str_radix(p, 16).ok()?,
    )?;
    Some(json!({"driver":b.driver,"shared":b.shared,"curve":b.curve}))
}
fn validate(row: &Value, file: Portable) -> Result<Patch> {
    if file.batteryhub_rule != 1
        || row["id"] != file.id
        || row["engine"] != file.engine
        || !valid_label(&file.name, 96)
    {
        return Err("配置格式错误".into());
    }
    let snapshot = library::snapshot();
    let base = snapshot.configs.get(&file.id).cloned().unwrap_or_default();
    if file.source.is_some() && file.source != source(&file.id) {
        return Err("设备型号、版本或规则状态已变化".into());
    }
    let config = file.config.unwrap_or_else(|| base.clone());
    if config.icon != base.icon || !config.compatible(&base) {
        return Err("配置格式错误".into());
    }
    let mut templates = BTreeMap::new();
    for (k, t) in file.templates {
        let w = snapshot
            .protocols
            .get(&k)
            .filter(|w| base.reports.contains(&k) && t.compatible(w))
            .ok_or("配置格式错误")?;
        if &t != w {
            templates.insert(k, t);
        }
    }
    let name = file.name.trim();
    Ok(Patch {
        name: (row["baseName"] != name).then(|| name.to_owned()),
        icon: file.icon,
        config: (config != base).then_some(config),
        templates,
        deleted: false,
    })
}
pub(super) fn command(action: &str, data: &Value) -> Result<Value> {
    let rows = rows()?;
    if action == "ruleIndex" {
        return Ok(Value::Array(rows));
    }
    let id = data["rule"].as_str().ok_or("请选择设备库规则")?;
    let row = rows
        .into_iter()
        .find(|r| r["id"] == id)
        .ok_or("设备库规则不存在")?;
    if action == "rulePreview" {
        let patch = validate(
            &row,
            serde_json::from_value(data["file"].clone()).map_err(|_| "配置格式错误")?,
        )?;
        let mut preview = row;
        preview["name"] = patch
            .name
            .map(Value::from)
            .unwrap_or_else(|| preview["baseName"].clone());
        preview["icon"] = json!(patch.icon);
        preview["edited"] = false.into();
        preview["imported"] = data["file"].clone();
        return Ok(preview);
    }
    if action == "ruleFile" {
        let config = library::config(id);
        let snapshot = library::snapshot();
        let file = Portable {
            templates: config
                .reports
                .iter()
                .map(|k| {
                    (
                        k.clone(),
                        report(id, k)
                            .filter(|w| w.compatible(&snapshot.protocols[k]))
                            .unwrap_or_else(|| snapshot.protocols[k].clone()),
                    )
                })
                .collect(),
            config: Some(config),
            source: source(id),
            batteryhub_rule: 1,
            id: id.into(),
            engine: row["engine"].as_str().unwrap().into(),
            name: row["name"].as_str().unwrap().into(),
            icon: serde_json::from_value(row["icon"].clone()).map_err(|e| e.to_string())?,
        };
        let safe: String = id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        return Ok(
            json!({"filename":format!("BatteryHub-{safe}.json"),"json":serde_json::to_string_pretty(&file).map_err(|e|e.to_string())?}),
        );
    }
    {
        let mut changes = CHANGES.write().map_err(|e| e.to_string())?;
        let map = changes.as_mut().map_err(|e| e.clone())?;
        let mut next = map.clone();
        let mut patch = next.remove(id).unwrap_or_default();
        match action {
            "ruleDelete" => patch.deleted = true,
            "ruleRestore" => patch.deleted = false,
            "ruleReset" => patch = Patch::default(),
            "ruleEdit" => {
                patch = validate(
                    &row,
                    serde_json::from_value(data["file"].clone()).map_err(|_| "配置格式错误")?,
                )?
            }
            _ => return Err("配置格式错误".into()),
        }
        if patch != Patch::default() {
            next.insert(id.into(), patch);
        }
        let buf = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
        if buf.len() > 1024 * 1024 {
            return Err("配置文件过大".into());
        }
        atomic_write(FILE, &buf)?;
        *map = next;
    }
    super::super::notify_change();
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_exact_native_route_matches_the_protocol_dispatch() {
        let snapshot = library::snapshot();
        for id in snapshot.adapters.keys() {
            let Some((v, p)) = id.split_once(':').and_then(|(v, p)| {
                Some((
                    u16::from_str_radix(v, 16).ok()?,
                    u16::from_str_radix(p, 16).ok()?,
                ))
            }) else {
                continue;
            };
            let key = format!("{v:04X}:{p:04X}");
            assert_eq!(
                super::super::super::models::polling_routes(v, p).join("+"),
                snapshot.adapters[&key].adapter,
                "{key}"
            );
            assert_eq!(binding((v, p)), key);
        }
    }
    #[test]
    fn exported_template_changes_a_real_field_without_changing_shared_layout() {
        let target = json!({"rule":"3434:D030"});
        let export = command("ruleFile", &target).unwrap();
        let mut file: Value = serde_json::from_str(export["json"].as_str().unwrap()).unwrap();
        let row = rows()
            .unwrap()
            .into_iter()
            .find(|r| r["id"] == file["id"])
            .unwrap();
        let check = |f: &Value| validate(&row, serde_json::from_value(f.clone()).unwrap());
        let frame = [164, 86, 160, 15, 0, 36, 0];
        let percent = |w: &Wire| w.decode(&frame).unwrap().percent;
        assert_eq!(percent(&library::snapshot().protocols["QMK"]), 86);
        file["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        assert_eq!(percent(&check(&file).unwrap().templates["QMK"]), 36);
        assert_eq!(percent(&library::snapshot().protocols["QMK"]), 86);
        file["templates"]["QMK"]["frames"][0]["percent"] = json!(99);
        assert!(check(&file).is_err());
        file["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        file["templates"]["QMK"]["request"][1] = json!(0);
        assert!(check(&file).is_err());
    }
    #[test]
    fn library_overlays_cannot_change_protocol_or_target() {
        let row = json!({"id":"1234:ABCD","engine":"Receiver","baseName":"Receiver"});
        let mut file = json!({"id":"1234:ABCD","engine":"Receiver","batteryhubRule":1,"icon":"mouse","name":"Desk"});
        let check = |f: &Value| validate(&row, serde_json::from_value(f.clone()).unwrap());
        assert_eq!(check(&file).unwrap().icon, Some(DeviceIcon::Mouse));
        file["engine"] = "Other".into();
        assert!(check(&file).is_err());
        file["engine"] = "Receiver".into();
        file["id"] = "0000:0000".into();
        assert!(check(&file).is_err());
        file["query"] = json!([1]);
        assert!(serde_json::from_value::<Portable>(file).is_err());
    }
}
