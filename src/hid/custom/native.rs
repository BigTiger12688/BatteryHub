//! Per-rule editing and export. Standalone local rules own their own edits,
//! even after a signed update supplies the same hardware ID.
use super::*;
use crate::{
    DeviceIcon,
    hid::{engine as library, models::Wire},
};
use std::sync::{LazyLock, RwLock};

const FILE: &str = "library-overrides.json";
pub(super) fn declares_collection(id: &str, pair: Product) -> bool {
    library::snapshot()
        .per_device
        .get(id)
        .is_some_and(|w| w.values().any(|v| v.collection == pair))
}
pub(super) fn target(id: &str) -> Result<Product> {
    let fail = "设备型号、版本或规则状态已变化";
    let (v, p) = id.split_once(':').ok_or(fail)?;
    let pair = (
        u16::from_str_radix(v, 16).map_err(|_| fail)?,
        u16::from_str_radix(p, 16).map_err(|_| fail)?,
    );
    if matches!(pair.0, 0 | 0xffff)
        || matches!(pair.1, 0 | 0xffff)
        || profile_policy::reserved(pair)
        || library::key(pair) != id
        || !library::snapshot().configs.contains_key(id)
    {
        return Err(fail.into());
    }
    Ok(pair)
}
pub(crate) fn registered(pair: Product) -> bool {
    library::snapshot()
        .adapters
        .contains_key(&library::key(pair))
}
pub(in crate::hid) fn options(id: &str) -> Option<library::Config> {
    let changes = CHANGES.read().ok()?;
    let snapshot = library::snapshot();
    let patch = changes.as_ref().ok()?.get(snapshot.override_key(id))?;
    let mut cfg = patch.config.clone()?;
    if let Some(fields) = &patch.changed_fields {
        let base = snapshot.configs.load(id)?;
        cfg.restore_unmodified(&base, fields);
    }
    Some(cfg)
}
pub(in crate::hid) fn report(id: &str, k: &str) -> Option<Wire> {
    CHANGES
        .read()
        .ok()?
        .as_ref()
        .ok()?
        .get(library::snapshot().override_key(id))?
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

// Community files often start as a copy of another product. An old model
// key in that file must not join two devices' history or hijack another feed.
// Use the same mapping before accounting a transfer and before publication.
pub(crate) fn device_key(pair: Product, key: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let snapshot = library::snapshot();
    if key.is_empty() || snapshot.local.is_empty() {
        return Cow::Borrowed(key);
    }
    let id = library::key(pair);
    if !snapshot.local.contains_key(&id) || key.strip_prefix("hid:") == Some(id.as_str()) {
        return Cow::Borrowed(key);
    }
    let prefix = format!("local-hid:{id}:");
    if key.starts_with(&prefix)
        || snapshot
            .schedules()
            .inputs
            .get(&pair)
            .is_some_and(|input| key.starts_with(&input.spec.identity))
    {
        Cow::Borrowed(key)
    } else {
        Cow::Owned(format!("{prefix}{key}"))
    }
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
struct Patch {
    #[serde(skip_serializing_if = "Option::is_none")]
    power_policy: Option<PowerPolicy>,
    name: Option<String>,
    icon: Option<DeviceIcon>,
    deleted: bool,
    config: Option<library::Config>,
    // Earlier versions persisted a whole config without field provenance.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_fields: Option<BTreeSet<String>>,
    templates: BTreeMap<String, Wire>,
}

// Keep a protocol transaction atomic. Never splice arrays from different
// revisions. Scalar options outside the transaction can follow future updates.
macro_rules! overlay_fields {
    ($($field:ident),+) => {
        impl library::Config {
            fn changed_fields(&self, base:&Self)->BTreeSet<String>{
                let mut fields=BTreeSet::new();
                $(if self.$field!=base.$field { fields.insert(stringify!($field).to_owned()); })+
                fields
            }
            fn restore_unmodified(&mut self, base:&Self, fields:&BTreeSet<String>){
                $(if !fields.contains(stringify!($field)){ self.$field.clone_from(&base.$field); })+
            }
        }
    };
}
overlay_fields!(
    flows,
    wireless,
    radio,
    endpoints,
    notification,
    icon,
    reports,
    transactions,
    raw_max,
    charging_value,
    grace_sec,
    calibration,
    step_percent,
    sample_seconds,
    charge_signal,
    interval_sec,
    timeout_ms
);
type Changes = BTreeMap<String, Patch>;

// Synchronize binding changes with validation and commit. Acquire only after
// building the lightweight catalog view (which needs the personal store).
pub(super) static COMMIT: Mutex<()> = Mutex::new(());
static CHANGES: LazyLock<RwLock<Result<Changes>>> = LazyLock::new(|| RwLock::new(load()));
fn load() -> Result<Changes> {
    let path = crate::monitor::data_dir().join(FILE);
    match fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Changes::new()),
        Err(e) => Err(e.to_string()),
        Ok(file) => {
            serde_json::from_reader(file.take(16 * 1024 * 1024 + 1)).map_err(|e| e.to_string())
        }
    }
}
// CLI and MCP run outside the desktop monitor. Refresh the overlay only for
// those explicit requests, never in the polling path.
pub(crate) fn refresh_for_assistant() -> Result<()> {
    let _commit = COMMIT.lock().map_err(|_| "设备库暂不可用")?;
    let latest = load()?;
    let mut changes = CHANGES.write().map_err(|e| e.to_string())?;
    if changes.as_ref().ok() != Some(&latest) {
        *changes = Ok(latest);
        invalidate();
    }
    Ok(())
}

// Called with COMMIT held, before reinstalling an inactive local base.
// An old edit must not silently override the file the user just reviewed.
pub(super) fn forget_inactive(key: &str) -> Result<()> {
    let mut changes = CHANGES.write().map_err(|e| e.to_string())?;
    let map = changes.as_mut().map_err(|e| e.clone())?;
    if map.contains_key(key) {
        let mut next = map.clone();
        next.remove(key);
        atomic_write(FILE, &serde_json::to_vec(&next).map_err(|e| e.to_string())?)?;
        *map = next;
    }
    Ok(())
}

pub(crate) fn policy_info(id: &str) -> Result<Value> {
    let (_, mut rows) = view(Some(id))?;
    let row = rows.pop().ok_or("Unknown library rule")?;
    Ok(
        json!({"rule":id, "deleted":row["deleted"]==true, "powerPolicy":power_policy(id).unwrap_or_default().assistant_view()}),
    )
}

pub(crate) fn power_policy(id: &str) -> Option<PowerPolicy> {
    let snapshot = library::snapshot();
    let personal = CHANGES.read().ok().and_then(|c| {
        c.as_ref()
            .ok()?
            .get(snapshot.override_key(id))?
            .power_policy
    });
    personal.or_else(|| snapshot.power_policies.get(id).copied())
}
pub(crate) fn deleted(id: &str) -> bool {
    CHANGES
        .read()
        .ok()
        .and_then(|c| {
            c.as_ref()
                .ok()?
                .get(library::snapshot().override_key(id))
                .map(|p| p.deleted)
        })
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
    !rule_id(d).is_some_and(|id| {
        deleted(id)
            || (!d.key.starts_with("custom:")
                && d.usb_id.or(d.input_id).is_some_and(super::replaced))
    })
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
    if let Some(sec) = library::with_config(id, |c| c.grace_sec) {
        d.library_grace_base = Some(d.grace_sec);
        d.grace_sec = sec;
    }
    let Some(id) = rule_id(d) else { return };
    let changes = CHANGES.read().unwrap_or_else(|e| e.into_inner());
    let snapshot = library::snapshot();
    let patch = changes
        .as_ref()
        .ok()
        .and_then(|m| m.get(snapshot.override_key(id)));
    let local = snapshot.local.get(id);
    let name = patch
        .and_then(|p| p.name.as_ref())
        .or_else(|| local.map(|r| &r.name));
    let icon = patch.map_or_else(|| local.and_then(|r| r.icon), |p| p.icon);
    if name.is_none() && icon.is_none() {
        return;
    }
    d.library_base = Some((d.name.clone(), d.icon));
    if let Some(name) = name {
        d.name.clone_from(name)
    }
    if let Some(icon) = icon {
        d.icon = Some(icon)
    }
}

// JSON rows belong to the response. Retaining a second tree of dynamic
// objects here costs more than the immutable index itself.
static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn revision() -> u64 {
    REV.load(std::sync::atomic::Ordering::Acquire)
}
// Editing a label must invalidate outstanding editors, not HID sessions.
static PRESENTATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) fn editor_revision() -> u64 {
    revision().wrapping_add(PRESENTATION.load(std::sync::atomic::Ordering::Acquire))
}
pub(super) fn invalidate_editor() {
    PRESENTATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}
pub(super) fn invalidate() {
    REV.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}
fn rows() -> Result<Vec<Value>> {
    Ok(view(None)?.1)
}
fn single_row(id: &str) -> Result<(u64, Value)> {
    let (version, mut rows) = view(Some(id))?;
    Ok((version, rows.pop().ok_or("设备库规则不存在")?))
}
fn view(only: Option<&str>) -> Result<(u64, Vec<Value>)> {
    // Initializing personal ownership may advance the revision on first use.
    for _ in 0..2 {
        let version = editor_revision();
        let rows = build_rows(only)?;
        if version == editor_revision() {
            return Ok((version, rows));
        }
    }
    Err("设备型号、版本或规则状态已变化".into())
}
fn build_rows(only: Option<&str>) -> Result<Vec<Value>> {
    let mut info = catalog::info_for(only)?;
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
        row["formats"] = json!(
            cfg.map(|c| c.reports.len() + c.flow_count())
                .unwrap_or_default()
        );
        row["baseName"] = row["name"].clone();
        let key = row["id"].as_str().unwrap();
        let default_icon = snapshot.local.get(key).and_then(|local| local.icon);
        if let Some(local) = snapshot.local.get(key) {
            let also_supplied = local.also_supplied;
            row["local"] = json!(true);
            row["alsoSupplied"] = json!(also_supplied);
            row["icon"] = json!(local.icon);
        }
        if let Some(p) = map.get(snapshot.override_key(row["id"].as_str().unwrap())) {
            if let Some(n) = &p.name {
                row["name"] = n.clone().into()
            }
            // Edits can supply different model names without changing the row
            // title. Only inspect the edited config already held in memory.
            if let Some(config) = &p.config {
                let labels = crate::library_files::files::search_names(
                    &json!(config),
                    row["name"].as_str().unwrap_or_default(),
                    row["id"].as_str().unwrap_or_default(),
                );
                if !labels.is_empty() {
                    let mut all = match row["searchNames"].take() {
                        Value::Array(labels) => labels,
                        _ => Vec::new(),
                    };
                    for label in labels {
                        if !all
                            .iter()
                            .any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(&label)))
                        {
                            all.push(Value::String(label));
                        }
                    }
                    row["searchNames"] = Value::Array(all);
                }
            }
            row["icon"] = json!(p.icon);
            row["deleted"] = p.deleted.into();
            row["edited"] = (p.name.is_some()
                || p.icon != default_icon
                || p.power_policy.is_some()
                || p.config.is_some()
                || !p.templates.is_empty())
            .into();
        }
    }
    Ok(rows)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Portable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) power_policy: Option<PowerPolicy>,
    pub(super) batteryhub_rule: u8,
    pub(super) id: String,
    pub(super) engine: String,
    pub(super) name: String,
    pub(super) icon: Option<DeviceIcon>,
    #[serde(default)]
    pub(super) config: Option<library::Config>,
    #[serde(default)]
    pub(super) templates: BTreeMap<String, Wire>,
    #[serde(default)]
    pub(super) source: Option<Value>,
}
fn source(id: &str) -> Option<Value> {
    let s = library::snapshot();
    if let Some(a) = s.adapters.get(id) {
        return Some(json!({"adapter":a.adapter,"shared":a.shared,"pair":a.pair,"poll":a.poll}));
    }
    let (v, p) = id.split_once(':')?;
    let b = crate::hid::models::lookup(
        u16::from_str_radix(v, 16).ok()?,
        u16::from_str_radix(p, 16).ok()?,
    )?;
    Some(b.portable_source())
}
// A JSON file taken directly from device-library/rules has no UI wrapper.
// Normalize it through the same strongly typed decoder used at activation.
pub(super) fn normalize(row: &Value, id: &str, file: &Value) -> Result<Portable> {
    if file.get("batteryhubRule").is_some() {
        let mut portable: Portable =
            serde_json::from_value(file.clone()).map_err(|_| "配置格式错误")?;
        // Older wrapped exports omitted power entirely. Only fill that
        // omission. Explicit tables must match the current binding.
        if let Some(Value::Object(origin)) = &mut portable.source
            && origin.contains_key("driver")
            && !origin.contains_key("power")
            && let Some(active) = source(id)
            && let Some(power) = active.get("power")
        {
            origin.insert("power".to_owned(), power.clone());
        }
        return Ok(portable);
    }
    let (key, engine, name, power_policy, config, templates, origin) =
        if file.get("adapter").is_some() {
            let a: library::Adapter =
                serde_json::from_value(file.clone()).map_err(|_| "配置格式错误")?;
            (
                a.id,
                a.adapter.clone(),
                a.name,
                a.power_policy,
                std::sync::Arc::unwrap_or_clone(a.config),
                a.templates,
                json!({"adapter":a.adapter,"shared":a.shared,"pair":a.pair,"poll":a.poll}),
            )
        } else {
            let mut b: crate::hid::models::Binding =
                serde_json::from_value(file.clone()).map_err(|_| "配置格式错误")?;
            b.resolve()?;
            let source = b.portable_source();
            let engine = b.engine();
            (
                b.product,
                engine,
                b.name,
                b.power_policy,
                std::sync::Arc::unwrap_or_clone(b.config),
                b.templates,
                source,
            )
        };
    if id != key
        || templates.len() != config.reports.len()
        || !config.reports.iter().all(|k| templates.contains_key(k))
    {
        return Err("配置格式错误".into());
    }
    Ok(Portable {
        batteryhub_rule: 1,
        id: key,
        power_policy,
        engine: row["engine"].as_str().unwrap_or(&engine).into(),
        name,
        icon: None,
        config: Some(config),
        templates,
        source: Some(origin),
    })
}
// Profile rows without a native route can still carry display-only
// overrides. A known native route must pass its own file validation.
fn edit_base(s: &library::Snapshot, id: &str) -> Result<std::sync::Arc<library::Config>> {
    if !s.configs.contains_key(id) {
        return Ok(Default::default());
    }
    s.configs
        .load(id)
        .ok_or_else(|| "设备型号、版本或规则状态已变化".into())
}
fn validate(row: &Value, mut file: Portable) -> Result<Patch> {
    if file.batteryhub_rule != 1
        || row["id"] != file.id
        || row["engine"] != file.engine
        || !valid_label(&file.name, 96)
    {
        return Err("配置格式错误".into());
    }
    let snapshot = library::snapshot();
    let base = edit_base(&snapshot, &file.id)?;
    // Older exports contained a read-only channel list in the source
    // metadata. Never execute it. The binding supplies its trusted channels.
    if let Some(Value::Object(origin)) = &mut file.source
        && origin.contains_key("adapter")
    {
        origin.remove("channels");
    }
    if file.source.is_some() && file.source != source(&file.id) {
        return Err("设备型号、版本或规则状态已变化".into());
    }
    let config = file
        .config
        .map(|c| c.inherit(&base))
        .unwrap_or_else(|| (*base).clone());
    if config.icon != base.icon || !config.compatible(&base) {
        return Err("配置格式错误".into());
    }
    let mut templates = BTreeMap::new();
    for (k, t) in file.templates {
        let w = snapshot
            .wire(&file.id, &k)
            .filter(|w| base.reports.contains(&k) && t.compatible(w))
            .ok_or("配置格式错误")?;
        if t != w {
            templates.insert(k, t);
        }
    }
    let name = file.name.trim();
    Ok(Patch {
        power_policy: file
            .power_policy
            .filter(|p| Some(p) != snapshot.power_policies.get(&file.id)),
        name: (row["baseName"] != name).then(|| name.to_owned()),
        icon: file.icon,
        changed_fields: (config != *base).then(|| config.changed_fields(&base)),
        config: (config != *base).then_some(config),
        templates,
        deleted: false,
    })
}
fn portable(row: &Value, id: &str, incoming: Option<&Patch>) -> Result<Portable> {
    let snapshot = library::snapshot();
    // A missing or damaged lazy rule is not an empty editable decoder.
    let base = edit_base(&snapshot, id)?;
    let config = match incoming {
        None => library::effective(id, &base).into_owned(),
        Some(p) => p.config.clone().unwrap_or_else(|| (*base).clone()),
    };
    let templates = config
        .reports
        .iter()
        .map(|k| {
            let wire = snapshot
                .wire(id, k)
                .ok_or("设备型号、版本或规则状态已变化")?;
            let value = match incoming {
                Some(p) => p.templates.get(k).cloned(),
                None => report(id, k).filter(|w| w.compatible(&wire)),
            };
            Ok((k.clone(), value.unwrap_or(wire)))
        })
        .collect::<Result<_>>()?;
    let (name, icon) = match incoming {
        Some(p) => (
            p.name
                .clone()
                .unwrap_or_else(|| row["baseName"].as_str().unwrap_or_default().to_owned()),
            p.icon,
        ),
        None => (
            row["name"].as_str().unwrap_or_default().to_owned(),
            serde_json::from_value(row["icon"].clone()).map_err(|e| e.to_string())?,
        ),
    };
    Ok(Portable {
        power_policy: match incoming {
            Some(p) => p
                .power_policy
                .or_else(|| snapshot.power_policies.get(id).copied()),
            None => power_policy(id),
        },
        config: Some(config),
        templates,
        source: source(id),
        batteryhub_rule: 1,
        id: id.into(),
        engine: row["engine"].as_str().unwrap().into(),
        name,
        icon,
    })
}
pub(super) fn read_input(data: &Value) -> Result<Value> {
    let raw = data.get("json").and_then(Value::as_str);
    let file = if let Some(raw) = raw {
        if raw.len() > MAX_IMPORT {
            return Err("导入文件不能超过 64 KiB".into());
        }
        let raw = raw.trim_start_matches('\u{feff}');
        let mut value: Value = serde_json::from_str(raw).map_err(|_| "配置格式错误")?;
        let cleaned;
        let raw = if value.get("compat").is_some() {
            catalog::check_import(&mut value)?;
            cleaned = value.to_string();
            cleaned.as_str()
        } else {
            raw
        };
        // Reject duplicate structural fields before Value can collapse them.
        if value.get("batteryhubRule").is_some() {
            serde_json::from_str::<Portable>(raw).map_err(|_| "配置格式错误")?;
        } else if value.get("adapter").is_some() {
            serde_json::from_str::<library::Adapter>(raw).map_err(|_| "配置格式错误")?;
        } else {
            serde_json::from_str::<crate::hid::models::Binding>(raw).map_err(|_| "配置格式错误")?;
        }
        value
    } else {
        let mut v = data["file"].clone();
        if v.get("compat").is_some() {
            catalog::check_import(&mut v)?;
        }
        v
    };
    Ok(file)
}

pub(super) fn command(action: &str, data: &Value) -> Result<Value> {
    if matches!(action, "ruleIndex" | "rulePreview") {
        catalog::community::refresh_local()?;
    }
    if action == "ruleIndex" {
        return Ok(Value::Array(rows()?));
    }
    let id = data["rule"].as_str().ok_or("请选择设备库规则")?;
    if matches!(action, "ruleInstall" | "ruleUseLibrary") {
        return catalog::community::change(action, id, data);
    }
    let (version, row) = if action == "rulePreview" {
        let (version, mut rows) = view(Some(id))?;
        let Some(row) = rows.pop() else {
            return catalog::community::preview(id, &read_input(data)?, version);
        };
        (version, row)
    } else {
        catalog::community::refresh_target(id)?;
        single_row(id)?
    };
    let _commit = COMMIT.lock().map_err(|_| "设备库暂不可用")?;
    if version != editor_revision()
        || data
            .get("revision")
            .is_some_and(|v| v.as_u64() != Some(version))
    {
        return Err("设备型号、版本或规则状态已变化".into());
    }
    if action == "rulePreview" {
        let file = read_input(data)?;
        let normalized = normalize(&row, id, &file)?;
        let patch = match validate(&row, normalized) {
            Ok(patch) => patch,
            Err(problem) if data["json"].is_string() && crate::hid::models::pair(id).is_some() => {
                // A complete imported file may describe a different hardware
                // revision with its own transport. Do not merge incompatible
                // commands with the currently installed decoder.
                let mut preview =
                    catalog::community::preview_route(id, &file, version, row["personal"] == true)
                        .map_err(|_| problem)?;
                preview["adding"] = json!(false);
                preview["replaceRoute"] = json!(true);
                preview["deleted"] = row["deleted"].clone();
                preview["current"] = json!(portable(&row, id, None)?);
                return Ok(preview);
            }
            Err(problem) => return Err(problem),
        };
        // Preview precisely the snapshot that will be applied, including
        // inherited base defaults. Never mix local templates into another file.
        let imported = portable(&row, id, Some(&patch))?;
        let current = portable(&row, id, None)?;
        let mut preview = row;
        preview["name"] = json!(imported.name);
        preview["icon"] = json!(imported.icon);
        preview["revision"] = json!(version);
        preview["current"] = json!(current);
        preview["imported"] = json!(imported);
        preview["identical"] = json!(preview["current"] == preview["imported"]);
        return Ok(preview);
    }
    if action == "ruleFile" {
        let file = portable(&row, id, None)?;
        let safe: String = id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let mut exported = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
        if exported.len() > 65536 {
            exported = serde_json::to_string(&file).map_err(|e| e.to_string())?;
        }
        if exported.len() > MAX_IMPORT {
            return Err("配置文件过大".into());
        }
        return Ok(
            json!({"filename":format!("BatteryHub-{safe}.json"),"json":exported,"revision":version}),
        );
    }
    let (availability_changed, changed) = {
        let mut changes = CHANGES.write().map_err(|e| e.to_string())?;
        let map = changes.as_mut().map_err(|e| e.clone())?;
        let mut next = map.clone();
        let snapshot = library::snapshot();
        let key = snapshot.override_key(id);
        let baseline = Patch {
            icon: snapshot.local.get(id).and_then(|local| local.icon),
            ..Patch::default()
        };
        let mut patch = next.remove(key).unwrap_or_else(|| baseline.clone());
        let deleted = patch.deleted;
        match action {
            "ruleDelete" => patch.deleted = true,
            "ruleRestore" => patch.deleted = false,
            "ruleReset" => patch = baseline.clone(),
            "ruleEdit" => {
                patch = validate(&row, normalize(&row, id, &data["file"])?)?;
                if serde_json::to_vec(&portable(&row, id, Some(&patch))?)
                    .map_err(|e| e.to_string())?
                    .len()
                    > MAX_IMPORT
                {
                    return Err("配置文件过大".into());
                }
            }
            _ => return Err("配置格式错误".into()),
        }
        let availability_changed = patch.deleted != deleted;
        if patch != baseline {
            next.insert(key.into(), patch);
        }
        if *map == next {
            return Ok(Value::Null);
        }
        let buf = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
        if buf.len() > 16 * 1024 * 1024 {
            return Err("配置文件过大".into());
        }
        atomic_write(FILE, &buf)?;
        let changed = Instant::now();
        *map = next;
        invalidate();
        (availability_changed, changed)
    };
    drop(_commit);
    if availability_changed && id.starts_with("official-") {
        catalog::forget_before(id, changed);
    }
    super::super::events::invalidate();
    super::super::notify_change();
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updated_defaults_follow_the_library_except_for_local_fields() {
        let original = library::Config {
            interval_sec: Some(30),
            grace_sec: Some(45),
            ..Default::default()
        };
        let mut local = library::Config {
            grace_sec: Some(75),
            ..original.clone()
        };
        let changed = local.changed_fields(&original);
        let update = library::Config {
            interval_sec: Some(5),
            grace_sec: Some(60),
            ..original
        };
        local.restore_unmodified(&update, &changed);
        assert_eq!(local.interval_sec, Some(5));
        assert_eq!(local.grace_sec, Some(75));
    }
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
    fn individual_files_import_without_a_protocol_directory() {
        let doc: Value = serde_json::from_slice(crate::library_files::bundled()).unwrap();
        assert!(doc.get("protocols").is_none());
        for row in doc["rules"].as_array().unwrap() {
            if row.get("profile").is_some() {
                continue;
            }
            let key = row["product"].as_str().or(row["id"].as_str()).unwrap();
            assert!(
                row["templates"].as_object().is_some_and(|m| !m.is_empty())
                    || row["config"]["flows"]
                        .as_array()
                        .is_some_and(|f| !f.is_empty()),
                "missing local transaction {key}"
            );
            let exported = command("ruleFile", &json!({"rule":key})).unwrap();
            let data = exported["json"].as_str().unwrap();
            assert!(data.len() <= 65536, "{key}: {}", data.len());
            let file: Value = serde_json::from_str(data).unwrap();
            command("rulePreview", &json!({"rule":key,"file":file}))
                .unwrap_or_else(|e| panic!("export {key}: {e}"));
            let preview = command("rulePreview", &json!({"rule":key,"file":row}))
                .unwrap_or_else(|e| panic!("{key}: {e}"));
            assert_eq!(preview["imported"]["id"], key);
            assert_eq!(preview["current"], file, "preview of current rule {key}");
            let reopened = command("rulePreview", &json!({"rule":key,"json":data})).unwrap();
            assert_eq!(reopened["identical"], true, "{key}");
            assert_eq!(reopened["imported"], file, "{key}");
            for field in ["curve", "power"] {
                assert_eq!(file["source"][field], row[field], "{key} {field} export");
                assert_eq!(
                    preview["imported"]["source"][field], row[field],
                    "{key} {field} import"
                );
            }
            if let Some(map) = row["templates"].as_object() {
                for (name, wire) in map {
                    assert_eq!(
                        preview["imported"]["templates"][name]["request"],
                        wire["request"]
                    );
                }
            }
        }
    }
    #[test]
    fn calibration_overlay_survives_preview_without_mutating_the_original() {
        let key = "1038:230A";
        let original = command("ruleFile", &json!({"rule":key})).unwrap();
        let mut file: Value = serde_json::from_str(original["json"].as_str().unwrap()).unwrap();
        file["config"]["calibration"] = json!({"reportedLevel":"fuelGauge","curveSource":"measured","lowAt":8,"resolution":3,"preferredSource":"reported","learning":false});
        let preview = |file: &Value| command("rulePreview", &json!({"rule":key,"file":file}));
        let imported = preview(&file).unwrap()["imported"].clone();
        assert_eq!(
            imported["config"]["calibration"],
            file["config"]["calibration"]
        );
        assert!(preview(&imported).is_ok());
        file["config"]["calibration"]["lowAt"] = json!(75);
        assert!(preview(&file).is_err());
        assert_eq!(original, command("ruleFile", &json!({"rule":key})).unwrap());
    }
    #[test]
    fn export_validates_calibration_and_reads_older_wrappers() {
        let key = "046D:0AAA";
        let exported = command("ruleFile", &json!({"rule":key})).unwrap();
        let mut file: Value = serde_json::from_str(exported["json"].as_str().unwrap()).unwrap();
        let preview = |file: &Value| command("rulePreview", &json!({"rule":key,"file":file}));
        let power = file["source"]["power"].clone();
        assert!(power["chargeCurve"].is_object());
        file["source"]["power"]["voltageOnly"][0][1] = json!(17);
        assert!(preview(&file).is_err());
        file["source"].as_object_mut().unwrap().remove("power");
        assert_eq!(
            preview(&file).unwrap()["imported"]["source"]["power"],
            power
        );
    }
    #[test]
    fn edits_change_the_request_and_decode_within_a_single_profile() {
        let exported = command("ruleFile", &json!({"rule":"1038:230A"})).unwrap();
        let mut file: Value = serde_json::from_str(exported["json"].as_str().unwrap()).unwrap();
        let row = rows()
            .unwrap()
            .into_iter()
            .find(|r| r["id"] == file["id"])
            .unwrap();
        let check = |f: &Value| validate(&row, serde_json::from_value(f.clone()).unwrap());
        let read = |f: &Value| {
            check(f)
                .unwrap()
                .config
                .unwrap_or_else(|| library::config("1038:230A"))
                .flows[0]
                .simulate(&[176, 0, 0, 3, 0, 84, 30, 45])
                .unwrap()
        };
        let (q, d) = read(&file);
        assert_eq!((q[1], d.percent), (176, 84));
        file["config"]["flows"][0]["steps"][0]["request"][1] = json!(177);
        file["config"]["flows"][0]["fields"][0]["from"] = json!([0, 7]);
        file["config"]["flows"][0]["fields"][0]["label"] = json!("Desk");
        let (q, d) = read(&file);
        assert_eq!((q[1], d.percent), (177, 45));
        file["config"]["flows"][0]["steps"][0]["request"][0] = json!(1);
        assert!(check(&file).is_err());
    }
    #[test]
    fn single_rule_rows_match_the_directory() {
        for row in rows().unwrap() {
            let id = row["id"].as_str().unwrap();
            assert_eq!(single_row(id).unwrap().1, row);
        }
        assert!(single_row("no-such-rule").is_err());
    }
    #[test]
    fn rule_view_loads_only_one_full_profile() {
        let begin = Instant::now();
        let rows = command("ruleIndex", &json!({})).unwrap();
        let first = begin.elapsed();
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .all(|r| r.get("templates").is_none())
        );
        let begin = Instant::now();
        for _ in 0..10 {
            assert_eq!(
                command("ruleIndex", &json!({}))
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .len(),
                rows.as_array().unwrap().len()
            )
        }
        let reopen = begin.elapsed() / 10;
        let begin = Instant::now();
        for _ in 0..100 {
            command("ruleFile", &json!({"rule":"3434:D030"})).unwrap();
        }
        eprintln!(
            "summary cold {first:?}, warm {reopen:?}, single {:?}",
            begin.elapsed() / 100
        );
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
        assert_eq!(percent(&library::snapshot().fallback("QMK")), 86);
        file["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        assert_eq!(percent(&check(&file).unwrap().templates["QMK"]), 36);
        assert_eq!(percent(&library::snapshot().fallback("QMK")), 86);
        file["templates"]["QMK"]["frames"][0]["percent"] = json!(99);
        assert!(check(&file).is_err());
        file["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        file["templates"]["QMK"]["request"][1] = json!(0);
        assert_eq!(check(&file).unwrap().templates["QMK"].request[1], 0);
        file["templates"]["QMK"]["request"][0] = json!(255);
        assert!(check(&file).is_err());
    }
    #[test]
    fn visual_edits_roundtrip_and_legacy_overrides_inherit_their_own_layout() {
        let file = |id: &str| -> Value {
            let v = command("ruleFile", &json!({"rule":id})).unwrap();
            serde_json::from_str(v["json"].as_str().unwrap()).unwrap()
        };
        let check = |v: &Value| command("rulePreview", &json!({"rule":v["id"],"file":v}));
        let mut dual = file("3547:0411");
        let frames = dual["templates"]["Dual"]["frames"].as_array_mut().unwrap();
        let mut third = frames[0].clone();
        third["label"] = json!("TX3");
        frames.push(third);
        assert_eq!(
            check(&dual).unwrap()["imported"]["templates"]["Dual"]["frames"][2]["label"],
            "TX3"
        );
        dual["templates"]["Dual"]["frames"][2]["label"] = json!("");
        assert!(check(&dual).is_err());
        let mut hid = file("1038:230A");
        let steps = hid["config"]["flows"][0]["steps"].as_array_mut().unwrap();
        steps.push(steps[0].clone());
        assert!(check(&hid).is_ok());
        hid["config"]["flows"][0]["steps"][1]["request"][0] = json!(255);
        assert!(check(&hid).is_err());
        for (id, section) in [
            ("3434:D030", "endpoints"),
            ("3554:FB56", "wireless"),
            ("046D:*", "radio"),
        ] {
            let mut v = file(id);
            v["config"]
                .as_object_mut()
                .unwrap()
                .remove(section)
                .unwrap();
            v["config"]["graceSec"] = json!(123);
            if v["source"]["adapter"].is_string() {
                v["source"]["channels"] = json!([]);
            }
            let row = rows().unwrap().into_iter().find(|r| r["id"] == id).unwrap();
            let patch = validate(&row, serde_json::from_value(v).unwrap()).unwrap();
            let c = patch.config.unwrap();
            assert_eq!(c.grace_sec, Some(123));
            assert_eq!(json!(c)[section], file(id)["config"][section]);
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
