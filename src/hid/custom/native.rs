//! The local library is an overlay. An imported rule can customize an
//! installed binding, never retarget a native protocol to arbitrary hardware.
use super::*;
use crate::DeviceIcon;
use std::sync::{LazyLock, RwLock};

const FILE: &str = "library-overrides.json";
static NATIVE: LazyLock<BTreeMap<String, (String, String)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../device-library/native.json"))
        .expect("native bindings")
});
static IDS: LazyLock<BTreeMap<Product, &'static str>> = LazyLock::new(|| {
    NATIVE
        .iter()
        .filter_map(|(id, (engine, _))| {
            let (v, p) = id.split_once(':')?;
            Some((
                (
                    u16::from_str_radix(v, 16).ok()?,
                    u16::from_str_radix(p, 16).ok()?,
                ),
                engine.as_str(),
            ))
        })
        .collect()
});

pub(crate) fn engine(pair: Product) -> Option<&'static str> {
    IDS.get(&pair).copied()
}
pub(crate) fn registered(pair: Product) -> bool {
    IDS.contains_key(&pair)
}

pub(crate) fn binding((v, p): Product) -> String {
    if !registered((v, p)) && super::super::models::lookup(v, p).is_none() {
        let family = format!("{v:04X}:*");
        if NATIVE.contains_key(&family) {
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
    NATIVE.contains_key(id).then_some(id)
}
pub fn visible(d: &Device) -> bool {
    !rule_id(d).is_some_and(deleted)
}

pub fn apply(d: &mut Device) {
    if let Some((name, icon)) = d.library_base.take() {
        d.name = name;
        d.icon = icon;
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
    let mut seen = BTreeSet::new();
    for row in &mut rows {
        if !row["id"].is_string() {
            row["id"] = row["product"].clone();
        }
        if !row["engine"].is_string() {
            row["engine"] = "HID".into();
        }
        seen.insert(row["id"].as_str().unwrap().to_owned());
    }
    for (id, (engine, name)) in NATIVE.iter() {
        if !seen.contains(id) {
            rows.push(json!({"id":id,"name":name,"engine":engine,"product":id}));
        }
    }
    let changes = CHANGES.read().map_err(|e| e.to_string())?;
    let map = changes.as_ref().map_err(Clone::clone)?;
    for row in &mut rows {
        row["baseName"] = row["name"].clone();
        if let Some(p) = map.get(row["id"].as_str().unwrap()) {
            if let Some(n) = &p.name {
                row["name"] = n.clone().into()
            }
            row["icon"] = json!(p.icon);
            row["deleted"] = p.deleted.into();
            row["edited"] = (p.name.is_some() || p.icon.is_some()).into();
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
}
fn validate(row: &Value, file: Portable) -> Result<Patch> {
    if file.batteryhub_rule != 1
        || row["id"] != file.id
        || row["engine"] != file.engine
        || !valid_label(&file.name, 96)
    {
        return Err("配置格式错误".into());
    }
    let name = file.name.trim();
    Ok(Patch {
        name: (row["baseName"] != name).then(|| name.to_owned()),
        icon: file.icon,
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
        return Ok(preview);
    }
    if action == "ruleFile" {
        let file = Portable {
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
        for &(v, p) in IDS.keys() {
            let key = format!("{v:04X}:{p:04X}");
            assert_eq!(
                super::super::super::models::polling_routes(v, p).join("+"),
                NATIVE[&key].0,
                "{key}"
            );
            assert_eq!(binding((v, p)), key);
        }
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
