//! Self-contained user files. No catalog registration, publisher credential,
//! network, connected receiver, or sample is needed to import a new product.
//! The user layer is separate from the immutable update and its version floor.
use super::*;
use crate::hid::models::Protocols;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const DIRECTORY: &str = "local-rules";
#[cfg(test)]
mod tests;
const STALE: &str = "设备型号、版本或规则状态已变化";
const INVALID: &str = "配置格式错误";
const INCOMPLETE: &str = "请导入包含完整读取步骤的设备配置";
const SYSTEM: &str = "该配置需要系统级读取功能，无法作为单台 USB 设备导入";

enum Route {
    Adapter(Box<engine::Adapter>),
    Binding(Arc<models::Binding>),
}

pub(super) struct Local {
    route: Route,
    file: native::Portable,
    templates: Protocols,
    override_key: String,
}

type Files = BTreeMap<String, Arc<Local>>;

pub(super) struct Layer {
    supplied: Details,
    files: Files,
}

impl Details {
    pub(super) fn locals(&self) -> Files {
        self.local
            .as_ref()
            .map(|l| l.files.clone())
            .unwrap_or_default()
    }

    fn supplied(&self) -> Self {
        self.local.as_ref().map_or(self, |l| &l.supplied).clone()
    }
}

fn filename(id: &str) -> Result<String> {
    let (v, p) = models::pair(id).ok_or(INVALID)?;
    if matches!(v, 0 | 65535) || p == 65535 {
        return Err(INVALID.into());
    }
    Ok(format!("{v:04X}-{p:04X}.json"))
}

impl Local {
    // Both portable exports and the one-file-per-device source tree use the
    // same runtime types. Reconstruct the route from data in this file only.
    fn parse(id: &str, input: &Value) -> Result<Self> {
        filename(id)?;
        // Raw device files can carry library metadata, just like imported JSON.
        let mut payload;
        let input = if input.get("compat").is_some() {
            payload = input.clone();
            super::check_import(&mut payload)?;
            &payload
        } else {
            input
        };
        let mut file = native::normalize(&Value::Null, id, input)?;
        if file.id != id || file.batteryhub_rule != 1 || !valid_label(&file.name, 96) {
            return Err(INVALID.into());
        }
        file.name = file.name.trim().to_owned();
        let config = file.config.as_ref().ok_or(INCOMPLETE)?;
        if !config.valid() {
            return Err(INVALID.into());
        }
        if config.flows.iter().any(|f| f.source().is_some())
            || config
                .wireless
                .as_ref()
                .is_some_and(|w| w.discovery.is_some())
        {
            return Err(SYSTEM.into());
        }
        let selector = models::pair(id).ok_or(INVALID)?;
        if profile_policy::reserved(selector) {
            return Err(SYSTEM.into());
        }
        if (config.flows.is_empty()
            && !file.source.as_ref().is_some_and(|s| s["poll"].is_object())
            && config.endpoints.is_empty()
            && config.radio.is_none()
            && config.notification.is_none()
            && config
                .wireless
                .as_ref()
                .is_none_or(|r| r.routes.is_empty() && r.slots.is_none()))
            || config.reports.len() != file.templates.len()
            || config.reports.iter().collect::<BTreeSet<_>>().len() != file.templates.len()
            || config
                .reports
                .iter()
                .any(|k| !file.templates.contains_key(k))
        {
            return Err(INCOMPLETE.into());
        }
        if file.templates.values().any(|w| {
            w.request.len() > 1024 || w.frames.len() > 24 || w.frames.iter().any(|f| !f.valid())
        }) || config.flows.iter().any(|flow| !valid_label(&flow.key, 128))
        {
            return Err(INVALID.into());
        }
        let mut source = file
            .source
            .clone()
            .unwrap_or_else(|| json!({"adapter":file.engine}));
        let origin = source.as_object_mut().ok_or(INVALID)?;
        origin.remove("channels");
        origin.insert("name".into(), json!(file.name));
        origin.insert("config".into(), json!(config));
        origin.insert("powerPolicy".into(), json!(file.power_policy));
        let route = if origin.contains_key("adapter") {
            origin.insert("id".into(), json!(id));
            let a: engine::Adapter = serde_json::from_value(source).map_err(|_| INVALID)?;
            if let Some(poll) = &a.poll
                && !a
                    .config
                    .reports
                    .first()
                    .and_then(|key| file.templates.get(key))
                    .is_some_and(|wire| poll.fits(&a.config, wire))
            {
                return Err(INCOMPLETE.into());
            }
            if !valid_label(&a.adapter, 96) || a.adapter != file.engine {
                return Err(INVALID.into());
            }
            file.source =
                Some(json!({"adapter":a.adapter,"shared":a.shared,"pair":a.pair,"poll":a.poll}));
            Route::Adapter(Box::new(a))
        } else {
            origin.insert("product".into(), json!(id));
            let mut binding: models::Binding =
                serde_json::from_value(source).map_err(|_| INVALID)?;
            binding.resolve()?;
            if binding.engine() != file.engine {
                return Err(INVALID.into());
            }
            file.source = Some(binding.portable_source());
            Route::Binding(Arc::new(binding))
        };
        let templates = std::mem::take(&mut file.templates);
        file.config = None;
        let mut entry = Self {
            route,
            file,
            templates,
            override_key: String::new(),
        };
        let bytes = entry.bytes()?;
        if bytes.len() > MAX_IMPORT {
            return Err("配置文件过大".into());
        }
        // Namespace edits by their own base, never by VID:PID alone. A new
        // receiver revision must not inherit offsets, commands or hidden flags.
        entry.override_key = format!("local:{id}:{:x}", Sha256::digest(bytes));
        Ok(entry)
    }

    fn config(&self) -> &Arc<engine::Config> {
        match &self.route {
            Route::Adapter(a) => &a.config,
            Route::Binding(b) => &b.config,
        }
    }

    fn portable(&self) -> native::Portable {
        native::Portable {
            config: Some((**self.config()).clone()),
            templates: self.templates.clone(),
            ..self.file.clone()
        }
    }

    fn bytes(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(&self.portable()).map_err(|_| INVALID.to_owned())
    }

    fn attach(&self, snapshot: &mut engine::Snapshot, models: &mut models::Index) {
        let id = self.file.id.as_str();
        let pair = models::pair(id).expect("parsed product key");
        let origin = engine::LocalOrigin {
            name: self.file.name.clone(),
            icon: self.file.icon,
            override_key: self.override_key.clone(),
            also_supplied: snapshot.configs.contains_key(id),
        };
        let shared = match &self.route {
            Route::Adapter(a) => a.shared.as_ref(),
            Route::Binding(b) => b.shared.as_ref(),
        };
        snapshot.install_local(
            id,
            origin,
            self.config().clone(),
            &self.templates,
            self.file.power_policy,
            shared,
        );
        match &self.route {
            Route::Adapter(a) => {
                models.remove(&pair);
                snapshot.adapters.insert(id.into(), (**a).clone());
            }
            Route::Binding(b) => {
                models.insert(pair, b.clone());
            }
        }
    }
}

// Build only on import, restart or update. Polls and searches continue to
// use the same exact product maps. No scan of the official files is needed.
pub(super) fn merge(supplied: Details, files: Files) -> Details {
    if files.is_empty() {
        return supplied;
    }
    let mut result = supplied.clone();
    let snapshot = Arc::make_mut(&mut result.snapshot);
    let models = Arc::make_mut(&mut result.models);
    let names = Arc::make_mut(&mut result.search_names);
    for (id, entry) in &files {
        // A private replacement may use the same ID for a different product.
        let labels =
            crate::library_files::files::search_names(&json!(entry.config()), &entry.file.name, id);
        if labels.is_empty() {
            names.remove(id);
        } else {
            names.insert(id.clone(), labels);
        }
        entry.attach(snapshot, models);
    }
    result.local = Some(Arc::new(Layer { supplied, files }));
    result
}

fn read_one(path: &Path) -> std::io::Result<Option<Local>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_IMPORT as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(decode_local(path, &bytes))
}

fn decode_local(path: &Path, bytes: &[u8]) -> Option<Local> {
    let raw = std::str::from_utf8(bytes).ok()?;
    let file = native::read_input(&json!({"json":raw})).ok()?;
    let id = file["id"].as_str().or_else(|| file["product"].as_str())?;
    if path.file_name()?.to_str()? != filename(id).ok()? {
        return None;
    }
    Local::parse(id, &file).ok()
}

fn directory() -> PathBuf {
    crate::monitor::data_dir().join(DIRECTORY)
}

type Mark = (u64, SystemTime);
type Stamp = BTreeMap<String, Mark>;

struct LocalIndex {
    marks: Stamp,
    retry: BTreeSet<String>,
}

static LOADED: Mutex<LocalIndex> = Mutex::new(LocalIndex {
    marks: Stamp::new(),
    retry: BTreeSet::new(),
});

fn mark(meta: fs::Metadata) -> std::io::Result<Mark> {
    Ok((meta.len(), meta.modified()?))
}

fn current_mark(path: &Path) -> std::io::Result<Option<Mark>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => mark(meta).map(Some),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// The timestamp of the directory misses in-place writes, and also changes
// when a text editor creates temporary files. Index personal profiles only.
// Windows supplies the file information in the directory enumeration itself.
fn stamp() -> std::io::Result<Stamp> {
    let mut files = Stamp::new();
    let entries = match fs::read_dir(directory()) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".json")) else {
            continue;
        };
        let id = stem.replace('-', ":");
        if stem.len() == 9 && filename(&id).is_ok() && entry.file_type()?.is_file() {
            files.insert(id, mark(entry.metadata()?)?);
        }
    }
    Ok(files)
}

// Called on catalog operations, never on the polling path. A sharing
// violation or an incomplete in-place edit cannot silently remove a route.
pub(crate) fn refresh_local() -> Result<()> {
    let mut loaded = LOADED.lock().map_err(|_| STALE)?;
    let marks = stamp().map_err(|e| e.to_string())?;
    if loaded.marks == marks && loaded.retry.is_empty() {
        return Ok(());
    }
    let mut files = locked(|lib| Ok(lib.details.locals()))?;
    let size = files.len();
    files.retain(|id, _| marks.contains_key(id));
    let mut changed = files.len() != size;
    let mut retry = BTreeSet::new();
    let dir = directory();
    for (id, mark) in &marks {
        if loaded.marks.get(id) == Some(mark) && !loaded.retry.contains(id) {
            continue;
        }
        match read_one(&dir.join(filename(id)?)) {
            Ok(Some(local)) => {
                if files
                    .get(id)
                    .is_none_or(|old| old.override_key != local.override_key)
                {
                    files.insert(id.clone(), Arc::new(local));
                    changed = true;
                }
            }
            Ok(None) if !files.contains_key(id) => (),
            _ => {
                retry.insert(id.clone());
            }
        }
    }
    if changed {
        with_state(|state| {
            locked(|lib| {
                let _commit = native::COMMIT.lock().map_err(|_| STALE)?;
                if stamp().map_err(|e| e.to_string())? != marks {
                    return Err(STALE.into());
                }
                let details = merge(lib.details.supplied(), files);
                let records = rebind_records(state, &details)?;
                lib.publish(state, records, details);
                Ok(())
            })
        })?;
    }
    *loaded = LocalIndex { marks, retry };
    Ok(())
}

// A direct export or edit can be the first operation after an external
// replacement. Check just that file on the common, unchanged path.
pub(in crate::hid::custom) fn refresh_target(id: &str) -> Result<()> {
    let Ok(name) = filename(id) else {
        return Ok(());
    };
    let loaded = LOADED.lock().map_err(|_| STALE)?;
    if !loaded.retry.contains(id)
        && current_mark(&directory().join(name)).is_ok_and(|m| loaded.marks.get(id).copied() == m)
    {
        return Ok(());
    }
    drop(loaded);
    refresh_local()?;
    if LOADED.lock().map_err(|_| STALE)?.retry.contains(id) {
        return Err(STALE.into());
    }
    Ok(())
}

pub(in crate::hid::custom) fn preview(id: &str, input: &Value, version: u64) -> Result<Value> {
    let owned = personal()?.contains(&models::pair(id).ok_or(INVALID)?);
    let value = preview_route(id, input, version, owned)?;
    if version != native::editor_revision() {
        return Err(STALE.into());
    }
    Ok(value)
}

pub(in crate::hid::custom) fn preview_route(
    id: &str,
    input: &Value,
    version: u64,
    owned: bool,
) -> Result<Value> {
    let entry = Local::parse(id, input)?;
    let file = entry.portable();
    let config = entry.config();
    Ok(json!({
        "id":id,"product":id,"baseName":file.name,"name":file.name,
        "engine":file.engine,"icon":file.icon,"defaultIcon":config.icon,
        "formats":config.reports.len()+config.flow_count(),"adding":true,
        "local":true,"personal":owned,"revision":version,"imported":file
    }))
}

// Only import/restore paths use this lock. It is outside the directory
// whose change stamp is watched by independent desktop and CLI sessions.
fn writer() -> Result<fs::File> {
    let root = crate::monitor::data_dir();
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("local-rules.lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock().map_err(|_| STALE)?;
    Ok(file)
}

pub(in crate::hid::custom) fn change(action: &str, id: &str, data: &Value) -> Result<Value> {
    let name = filename(id)?;
    let version = data["revision"].as_u64().ok_or(STALE)?;
    let addition = if action == "ruleInstall" {
        Some(Arc::new(Local::parse(id, &native::read_input(data)?)?))
    } else {
        None
    };
    let mut loaded = LOADED.lock().map_err(|_| STALE)?;
    with_state(|state| {
        locked(|lib| {
            let _commit = native::COMMIT.lock().map_err(|_| STALE)?;
            if version != native::editor_revision() {
                return Err(STALE.into());
            }
            let _writer = writer()?;
            if stamp().map_err(|e| e.to_string())? != loaded.marks || loaded.retry.contains(id) {
                return Err(STALE.into());
            }
            let supplied = lib.details.supplied();
            let mut files = lib.details.locals();
            if addition.is_some()
                && lib.details.snapshot.configs.contains_key(id) != (data["replaceRoute"] == true)
            {
                return Err(STALE.into());
            }
            let path = directory().join(&name);
            // Check the file's content for both replacement and restore. A
            // concurrent editor can keep the same length and timestamp.
            let old = files.get(id);
            if path.try_exists().map_err(|e| e.to_string())? {
                let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                if !metadata.is_file() || metadata.len() > MAX_IMPORT as u64 {
                    return Err(STALE.into());
                }
                match (old, read_one(&path).map_err(|e| e.to_string())?) {
                    (Some(saved), Some(disk)) if saved.override_key == disk.override_key => (),
                    (None, None) if addition.is_some() => {
                        fs::copy(&path, path.with_extension(format!("{}.bad", new_id())))
                            .map_err(|e| e.to_string())?;
                    }
                    _ => return Err(STALE.into()),
                }
            } else if old.is_some() {
                return Err(STALE.into());
            }
            let save = if let Some(local) = addition {
                let bytes = local.bytes()?;
                files.insert(id.into(), local);
                Some(bytes)
            } else {
                if !supplied.snapshot.configs.contains_key(id) || files.remove(id).is_none() {
                    return Err(STALE.into());
                }
                None
            };
            // Build before touching disk. A failed write cannot expose a partial
            // route or update the personal records, cache or displayed revision.
            let details = merge(supplied, files);
            let records = rebind_records(state, &details)?;
            if let Some(bytes) = save {
                fs::create_dir_all(directory()).map_err(|e| e.to_string())?;
                let key = details.snapshot.override_key(id);
                if key == lib.details.snapshot.override_key(id) {
                    return Err(STALE.into());
                }
                native::forget_inactive(key)?;
                atomic_write(&format!("{DIRECTORY}/{name}"), &bytes)?;
            } else {
                // Keep a recoverable copy separate from the active files.
                fs::rename(&path, path.with_extension("inactive")).map_err(|e| e.to_string())?;
            }
            // Only acknowledge our own change. Another writer may have
            // touched a different profile during the commit.
            if action != "ruleInstall" {
                loaded.marks.remove(id);
            } else if let Ok(Some(now)) = current_mark(&path) {
                loaded.marks.insert(id.into(), now);
            } else {
                loaded.retry.insert(id.into());
            }
            lib.publish(state, records, details);
            Ok(())
        })
    })?;
    crate::hid::notify_change();
    Ok(Value::Null)
}
