//! Signed, data-only HID library. The update layer authenticates downloaded
//! bytes before activation. This module also validates the entire document,
//! including every layout, and never merges it into personal profiles.
use super::*;
use crate::hid::{engine, models};
pub(super) mod community;
mod compat;
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

#[cfg(test)]
use crate::library_files::bundled;
const PREFERENCES: &str = "official-disabled.json";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<'a> {
    schema: u32,
    version: u32,
    #[serde(default)]
    updated: Option<String>,
    #[serde(default)]
    changes: Option<Changes>,
    #[serde(borrow)]
    rules: Vec<&'a serde_json::value::RawValue>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    zh: String,
    en: String,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Binding(Box<models::Binding>),
    Adapter(Box<engine::Adapter>),
    Profile(Box<Rule>),
}
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
    issue: u32,
    fingerprint: String,
    samples: u8,
}

#[derive(Default, Clone)]
pub(super) struct Details {
    compatibility: Arc<compat::Index>,
    local: Option<Arc<community::Layer>>,
    models: Arc<models::Index>,
    snapshot: Arc<engine::Snapshot>,
    meta: Value,
    by_id: Arc<HashMap<String, usize>>,
    by_product: Arc<HashMap<Product, Vec<usize>>>,
    search_names: Arc<HashMap<String, Vec<String>>>,
}

// One receiver ID can be sold under several names. Only enrich search
// metadata. Never resolve an identity, install a binding or open a device here.
fn model_names(id: &str) -> &'static [&'static str] {
    static INDEX: OnceLock<HashMap<&str, Vec<&str>>> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            let mut names = HashMap::<_, Vec<_>>::new();
            for line in include_str!("../../../device-library/legacy-model-names.tsv").lines() {
                if let Some((key, label)) = line.split_once('\t') {
                    names.entry(key).or_default().push(label);
                }
            }
            names
        })
        .get(id)
        .map_or(&[], Vec::as_slice)
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    pub(super) id: String,
    pub(super) release: u16,
    pub(super) profile: Profile,
    #[serde(default)]
    pub(super) review: Option<Review>,
}

type Endpoint = ((u16, u16, u16, u16), u16);
#[derive(Default)]
struct Endpoints {
    readable: BTreeSet<Endpoint>,
    busy: BTreeSet<Endpoint>,
}
impl Endpoints {
    fn blocked(&self, endpoint: Endpoint) -> bool {
        // A skipped copy of the same collection cannot make a second
        // receiver a unique target. A different usage does not block it.
        self.busy.contains(&endpoint)
            || (self.readable.contains(&endpoint) && self.busy.iter().any(|e| e.0 == endpoint.0))
    }
}
impl Rule {
    fn endpoint(&self) -> Endpoint {
        let layout = self.profile.layout();
        (
            (layout.vid, layout.pid, layout.usage_page, layout.usage),
            self.release,
        )
    }
}

// Build the trusted reference index without looking up its own drivers.
// Other snapshots must pass the same checks against this immutable baseline.
type Library = (Vec<Rule>, Details);
// Do not cache an I/O failure. A repair, including recovery of a
// discovery provider, must be usable in this same process.
fn base() -> Result<&'static Library> {
    static BASE: OnceLock<Library> = OnceLock::new();
    static BUILD: Mutex<()> = Mutex::new(());
    if let Some(index) = BASE.get() {
        return Ok(index);
    }
    let _guard = BUILD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(index) = BASE.get() {
        return Ok(index);
    }
    let bytes = crate::library_files::routing().map_err(|e| e.to_string())?;
    let index = decode(&bytes, true, |s| std::borrow::Cow::Owned(s.to_owned()))?;
    Ok(BASE.get_or_init(|| index))
}
pub(crate) fn prepare_index() -> Result<()> {
    base().map(drop)
}
pub(in crate::hid) fn base_models() -> Arc<models::Index> {
    base().expect("embedded bindings").1.models.clone()
}
pub(in crate::hid) fn base_snapshot() -> Arc<engine::Snapshot> {
    base().expect("embedded configuration").1.snapshot.clone()
}

fn check((rules, details): &Library) -> Result<()> {
    for rule in rules {
        rule.profile.validate()?;
        if rule.profile.layout().library_rule.is_some()
            || rule.profile.layout().shared_input().is_some()
        {
            return Err("设备已有专用驱动".into());
        }
        if let Some(review) = &rule.review {
            if review.issue == 0
                || !(2..=32).contains(&review.samples)
                || review.fingerprint != support_trial::fingerprint(&rule.profile)?
            {
                return Err("设备库试测指纹或样本无效".into());
            }
        } else if rule.profile.layout().has_query() {
            return Err("厂商查询缺少审核记录".into());
        }
    }
    let changes = &details.compatibility;
    let snapshot = &details.snapshot;
    models::validate_update(
        &details.models,
        &changes.declared,
        &changes.upgrades,
        &changes.withdrawn,
        snapshot,
    )?;
    if (!snapshot.configs.is_empty() || !details.models.is_empty())
        && !snapshot.check_update(&changes.upgrades, &changes.withdrawn)
    {
        return Err("设备库配置与接口不匹配".into());
    }
    Ok(())
}

// Decoding lazy members can fail until the recovery image is ready. Only a
// completed validation belongs to the immutable index for this process.
fn check_once(validated: &Mutex<bool>, validate: impl FnOnce() -> Result<()>) -> Result<()> {
    let mut done = validated.lock().unwrap_or_else(|e| e.into_inner());
    if !*done {
        validate()?;
        *done = true;
    }
    Ok(())
}

pub(super) fn parse(bytes: &[u8]) -> Result<Library> {
    if crate::library_files::is_bundle(bytes) {
        static CHECK: Mutex<bool> = Mutex::new(false);
        let base = base()?;
        check_once(&CHECK, || check(base))?;
        return Ok(base.clone());
    }
    let projected = if bytes.windows(8).any(|b| b == br#""compat""#) {
        Some(compat::project(bytes)?)
    } else {
        None
    };
    let source = projected.as_ref().map_or(bytes, |p| p.0.as_slice());
    let mut library = decode(source, false, |s| std::borrow::Cow::Owned(s.to_owned()))?;
    if let Some((_, index, count)) = projected {
        let details = &mut library.1;
        let mut index = index;
        index.hashes = std::mem::take(&mut Arc::make_mut(&mut details.compatibility).hashes);
        details.meta["signedCount"] = json!(count);
        details.compatibility = Arc::new(index);
    }
    check(&library)?;
    Ok(library)
}

fn decode(
    bytes: &[u8],
    embedded: bool,
    store: impl Fn(&str) -> std::borrow::Cow<'static, str>,
) -> Result<Library> {
    #[derive(Deserialize)]
    struct Source<'a> {
        #[serde(borrow)]
        config: Option<&'a serde_json::value::RawValue>,
    }
    #[derive(Deserialize)]
    struct Plans<'a> {
        #[serde(borrow)]
        flows: &'a serde_json::value::RawValue,
    }
    if bytes.len() > crate::library_files::files::MAX_DOCUMENT {
        return Err("设备库文件过大".into());
    }
    let doc: Document = serde_json::from_slice(bytes).map_err(|_| "设备库格式无效")?;
    if doc.schema != 1 || doc.version == 0 {
        return Err("设备库版本无效".into());
    }
    if doc
        .updated
        .as_ref()
        .is_some_and(|s| s.parse::<chrono::NaiveDate>().is_err())
        || doc
            .changes
            .as_ref()
            .is_some_and(|c| !valid_label(&c.zh, 512) || !valid_label(&c.en, 512))
    {
        return Err("设备库更新说明无效".into());
    }
    let mut details = Details {
        meta: json!({"version":doc.version,"updated":doc.updated,"changes":doc.changes,"bundled":embedded}),
        ..Default::default()
    };
    let mut rules = Vec::new();
    let mut ids = BTreeSet::new();
    let mut paths = std::collections::HashSet::new();
    let mut targets = BTreeSet::new();
    let mut snapshot = engine::Snapshot::default();
    let mut models = models::Index::new();
    // Discard the interning table once this generation has been constructed.
    let mut configs = HashMap::<String, Arc<engine::Config>>::new();
    let names = Arc::make_mut(&mut details.search_names);
    for (i, row) in doc.rules.into_iter().enumerate() {
        // Only a header generated by this executable's build can supply a
        // file offset. Signed downloads must always supply complete objects.
        let (row, header, labels) = if embedded && row.get().starts_with('[') {
            type Header<'a> = (
                &'a serde_json::value::RawValue,
                usize,
                BTreeMap<String, String>,
                Vec<String>,
            );
            let (raw, count, collections, labels): Header<'_> =
                serde_json::from_str(row.get()).map_err(|_| "设备库索引无效")?;
            (raw, Some((count, collections)), Some(labels))
        } else {
            (row, None, None)
        };
        let clean;
        let row = if row.get().contains(r#""compat""#) {
            let (contract, v) =
                compat::unpack(serde_json::from_str(row.get()).map_err(|_| "设备库格式无效")?)?;
            Arc::make_mut(&mut details.compatibility).embedded(&v, contract)?;
            clean = serde_json::value::to_raw_value(&v).map_err(|_| "设备库格式无效")?;
            &*clean
        } else {
            row
        };
        // Project names once per snapshot, before the plans are deferred.
        // A library search must never load a plan or scan the rules directory.
        let index_labels = |id: &str, name: &str| -> Result<()> {
            let mut labels = match labels {
                Some(v) => v,
                None => {
                    let raw: Value =
                        serde_json::from_str(row.get()).map_err(|_| "设备库格式无效")?;
                    crate::library_files::files::search_names(&raw["config"], name, id)
                }
            };
            for &label in if doc.version <= 10 {
                model_names(id)
            } else {
                &[]
            } {
                if !label.eq_ignore_ascii_case(name)
                    && !labels.iter().any(|s| s.eq_ignore_ascii_case(label))
                {
                    labels.push(label.to_string());
                }
            }
            if !labels.is_empty() {
                names.insert(id.to_string(), labels);
            }
            Ok(())
        };
        let mut intern = |id: &str, cfg: &mut Arc<engine::Config>| -> Result<()> {
            if let Some((count, _)) = &header {
                Arc::make_mut(cfg).defer_file(*count);
                return Ok(());
            }
            let source: Source = serde_json::from_str(row.get()).map_err(|_| "设备库格式无效")?;
            let Some(raw) = source.config else {
                return Ok(());
            };
            if !cfg.flows.is_empty()
                && cfg.radio.is_none()
                && cfg.wireless.is_none()
                && !cfg
                    .flows
                    .iter()
                    .any(crate::hid::flow::Flow::used_for_discovery)
            {
                let plans: Plans = serde_json::from_str(raw.get()).map_err(|_| "设备库格式无效")?;
                Arc::make_mut(cfg).compact(store(plans.flows.get()));
            }
            if !embedded
                && let Some(base) = engine::BASE.configs.shared(id)
                && base == cfg
            {
                *cfg = base.clone();
                return Ok(());
            }
            let same = configs
                .entry(raw.get().to_owned())
                .or_insert_with(|| cfg.clone());
            if same == cfg {
                *cfg = same.clone();
            }
            Ok(())
        };
        if !embedded {
            let v: Value = serde_json::from_str(row.get()).map_err(|_| "设备库格式无效")?;
            let id = v["product"]
                .as_str()
                .or(v["id"].as_str())
                .ok_or("设备库缺少规则标识")?;
            let id = if v.get("profile").is_some() {
                format!("official-{id}")
            } else {
                id.to_owned()
            };
            Arc::make_mut(&mut details.compatibility)
                .hashes
                .insert(id, crate::library_files::files::behavior_hash(v));
        }
        let entry: Entry = serde_json::from_str(row.get()).map_err(|_| "设备库格式无效")?;
        // The packed download must also be installable as separate files.
        // Never add a directory scan on the normal, indexed startup path.
        if !embedded {
            let id = match &entry {
                Entry::Adapter(a) => &a.id,
                Entry::Binding(b) => &b.product,
                Entry::Profile(p) => &p.id,
            };
            if !paths.insert(crate::library_files::rule_filename(id)?.to_ascii_lowercase()) {
                return Err("设备库规则文件名冲突".into());
            }
        }
        let mut rule = match entry {
            Entry::Adapter(mut a) => {
                index_labels(&a.id, &a.name)?;
                if let Some((_, refs)) = &header {
                    snapshot.register_headers(&a.id, refs.clone(), i + 1)?;
                }
                snapshot.register_policy(&a.id, a.power_policy);
                snapshot.register(&a.id, std::mem::take(&mut a.templates));
                snapshot.insert(&a.id, &mut a.config, a.shared.clone(), |cfg| {
                    intern(&a.id, cfg)
                })?;
                snapshot.adapters.insert(a.id.clone(), *a);
                continue;
            }
            Entry::Binding(b) => {
                let mut b = *b;
                index_labels(&b.product, &b.name)?;
                snapshot.insert(&b.product, &mut b.config, b.shared.clone(), |cfg| {
                    intern(&b.product, cfg)
                })?;
                if let Some((_, refs)) = &header {
                    snapshot.register_headers(&b.product, refs.clone(), i + 1)?;
                }
                snapshot.register_policy(&b.product, b.power_policy);
                snapshot.register(&b.product, std::mem::take(&mut b.templates));
                b.resolve()?;
                if !valid_label(&b.name, 128) || models.insert(b.ids()?, Arc::new(b)).is_some() {
                    return Err("设备库型号重复或名称无效".into());
                }
                continue;
            }
            Entry::Profile(r) => *r,
        };

        if rule.id.is_empty()
            || rule.id.len() > 64
            || !rule
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            || !ids.insert(rule.id.to_ascii_lowercase())
            || matches!(rule.release, 0 | 0xffff)
            || !targets.insert((rule.profile.ids(), rule.release))
        {
            return Err("设备库规则标识、版本或目标冲突".into());
        }
        rule.id.insert_str(0, "official-");
        snapshot.register_policy(&rule.id, rule.profile.power_policy);
        rules.push(rule);
    }
    if targets.iter().any(|(pair, _)| {
        models.contains_key(pair) || snapshot.adapters.contains_key(&engine::key(*pair))
    }) {
        return Err("设备库目标冲突".into());
    }
    // Index only the ordinary rule records. Bindings and adapters already
    // have their own maps. Each snapshot owns its offsets across activation.
    for (i, r) in rules.iter().enumerate() {
        Arc::make_mut(&mut details.by_id).insert(r.id.clone(), i);
        Arc::make_mut(&mut details.by_product)
            .entry(r.profile.ids())
            .or_default()
            .push(i);
    }
    details.models = Arc::new(models);
    details.meta["protocols"] = json!(snapshot.protocols.len());
    details.snapshot = Arc::new(snapshot);
    Ok((rules, details))
}

/// Read-only compatibility inspection, including when auditing the current
/// build's own catalog. Never installs files or touches HID.
pub fn library_report(bytes: &[u8]) -> Result<Value> {
    let (data, mut index, count) = compat::project(bytes)?;
    let mut library = decode(&data, false, |s| std::borrow::Cow::Owned(s.to_owned()))?;
    index.hashes = std::mem::take(&mut Arc::make_mut(&mut library.1.compatibility).hashes);
    let delta = index.diff(&compat::Index::default());
    library.1.compatibility = Arc::new(index);
    check(&library)?;
    let d = &library.1;
    Ok(
        json!({"version":d.meta["version"],"total":count,"effective":library.0.len()+d.snapshot.configs.len(),
        "changes":delta,"issues":d.compatibility.issues,"capabilities":compat::CAPABILITIES}),
    )
}
pub fn validate_library(bytes: &[u8]) -> Result<usize> {
    parse(bytes).map(|(rules, details)| rules.len() + details.snapshot.configs.len())
}

// A partial profile document is useful for layout validation. Only a complete
// snapshot may advance the persistent version floor.
// Hold the immutable validated graph across verified staging. Never
// publish it before the disk generation has been committed.
pub(crate) struct Prepared(Library);
impl Prepared {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self> {
        let library = parse(bytes)?;
        if library.1.models.is_empty() {
            return Err("设备库缺少基础型号".into());
        }
        Ok(Self(library))
    }
    pub(crate) fn signed_count(&self) -> usize {
        self.0.1.meta["signedCount"]
            .as_u64()
            .map_or_else(|| self.count(), |n| n as usize)
    }
    pub(crate) fn count(&self) -> usize {
        let (rules, details) = &self.0;
        rules.len() + details.snapshot.configs.len()
    }
    pub(crate) fn version(&self) -> u32 {
        let (_, details) = &self.0;
        details.meta["version"]
            .as_u64()
            .expect("decoded catalog version") as u32
    }
}
#[cfg(test)]
fn validate_snapshot(bytes: &[u8]) -> Result<usize> {
    Prepared::parse(bytes).map(|p| p.count())
}

struct Catalog {
    details: Details,
    sessions: BTreeMap<String, transaction::Session>,
    rules: Vec<Rule>,
    disabled: BTreeSet<String>,
    cache: BTreeMap<String, (Instant, Device)>,
    attempted: BTreeMap<String, Instant>,
}
impl Catalog {
    fn new() -> Result<Self> {
        let disabled = match fs::File::open(crate::monitor::data_dir().join(PREFERENCES)) {
            Ok(file) => serde_json::from_reader(file.take(MAX_STORE))
                .map_err(|_| "设备库停用列表无法读取")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
            Err(e) => return Err(e.to_string()),
        };
        let (rules, details) = base()?.clone();
        Ok(Self {
            rules,
            details,
            sessions: BTreeMap::new(),
            disabled,
            cache: BTreeMap::new(),
            attempted: BTreeMap::new(),
        })
    }

    fn list(&self) -> Value {
        Value::Array(
            self.rules
                .iter()
                .map(|rule| {
                    json!({
                        "id":rule.id,"profile":rule.profile,"release":rule.release,
                        "enabled":!self.disabled.contains(&rule.id)
                    })
                })
                .collect(),
        )
    }
    fn rule(&self, id: &str) -> Option<&Rule> {
        self.details.by_id.get(id).and_then(|i| self.rules.get(*i))
    }
    fn product_rules(&self, pair: Product) -> impl Iterator<Item = &Rule> {
        self.details
            .by_product
            .get(&pair)
            .into_iter()
            .flatten()
            .map(|i| &self.rules[*i])
    }
    fn active(&self, rule: &Rule) -> bool {
        let (vid, pid) = rule.profile.ids();
        !self.disabled.contains(&rule.id)
            && !self
                .details
                .snapshot
                .local
                .contains_key(&engine::key((vid, pid)))
            && !super::native::deleted(&rule.id)
            && !super::super::ignored(vid, pid)
            && self.rule(&rule.id) == Some(rule)
    }

    fn select_active(
        &mut self,
        owned: &BTreeSet<Product>,
        ignored: impl Fn(u16, u16) -> bool,
    ) -> Vec<Rule> {
        let mut selected = Vec::new();
        for r in &self.rules {
            let pair = r.profile.ids();
            if self.disabled.contains(&r.id)
                || self.details.snapshot.local.contains_key(&engine::key(pair))
                || super::native::deleted(&r.id)
                || owned.contains(&pair)
                || ignored(pair.0, pair.1)
            {
                // An inactive rule must neither schedule a timer nor replay
                // its old result if the user enables it again.
                self.sessions.remove(&r.id);
                self.cache.remove(&r.id);
                self.attempted.remove(&r.id);
            } else {
                selected.push(r.clone());
            }
        }
        selected
    }

    fn superseded(&self, id: &str, started: Instant) -> bool {
        self.attempted.get(id).is_some_and(|t| *t > started)
            || self.cache.get(id).is_some_and(|(t, _)| *t > started)
    }

    fn forget_runtime(&mut self, id: &str) {
        self.sessions.remove(id);
        self.cache.remove(id);
        self.attempted.remove(id);
    }

    fn forget_before(&mut self, id: &str, changed: Instant) {
        if !self.superseded(id, changed) {
            self.forget_runtime(id);
        }
    }

    // Unplugging a known receiver is not deletion of its rule. Releasing
    // the timer lets the same path be read immediately on reattachment.
    fn detached(&mut self, rule: &Rule, started: Instant, known: bool) {
        if self.superseded(&rule.id, started) || self.rule(&rule.id) != Some(rule) {
            return;
        }
        self.forget_runtime(&rule.id);
        if known && self.active(rule) {
            self.cache.insert(
                rule.id.clone(),
                (started, rule.profile.offline_row(&rule.id)),
            );
        }
    }

    fn due<'a>(
        &mut self,
        rules: &'a [Rule],
        present: &Endpoints,
        started: Instant,
        plan: &QueryPlan,
        force: crate::hid::Refresh,
        known_ids: &BTreeSet<String>,
    ) -> Vec<(Option<Instant>, &'a Rule)> {
        let mut pending = Vec::new();
        for r in rules {
            if present.blocked(r.endpoint()) {
                if !self.superseded(&r.id, started) && self.active(r) {
                    let seen = known_ids.contains(&r.id) || self.cache.contains_key(&r.id);
                    self.forget_runtime(&r.id);
                    if seen {
                        let row = Device::unavailable(format!("custom:{}", r.id));
                        self.cache.insert(r.id.clone(), (started, row));
                    }
                }
                continue;
            }
            // The remaining vendor collections of a composite receiver are
            // not proof that its battery endpoint is still attached.
            if !present.readable.contains(&r.endpoint()) {
                self.detached(r, started, known_ids.contains(&r.id));
                continue;
            }
            let time = self.attempted.get(&r.id).copied();
            if force.includes(r.profile.ids())
                || time.is_none_or(|t| {
                    r.profile
                        .due(&r.id, plan, started.saturating_duration_since(t))
                })
            {
                pending.push((time, r))
            }
        }
        pending
    }

    fn record_poll(
        &mut self,
        rule: &Rule,
        started: Instant,
        result: Option<Device>,
        denied: bool,
        has_preference: bool,
    ) {
        if self.superseded(&rule.id, started) || !self.active(rule) {
            return;
        }
        self.attempted.insert(rule.id.clone(), started);
        if result
            .as_ref()
            .is_none_or(|d| d.poll_deferred || !d.connected)
        {
            self.sessions.remove(&rule.id);
        }
        if let Some(device) = result {
            self.cache.insert(rule.id.clone(), (started, device));
            return;
        }
        let published = self.cache.contains_key(&rule.id);
        if denied && (published || has_preference) {
            let row = rule.profile.deferred_row(&rule.id, published);
            self.cache.insert(rule.id.clone(), (started, row));
        } else {
            // Never surface a never-seen product just because its rule paused.
            self.cache.remove(&rule.id);
        }
    }
}

static CATALOG: Mutex<Option<Catalog>> = Mutex::new(None);
fn locked<T>(f: impl FnOnce(&mut Catalog) -> Result<T>) -> Result<T> {
    let mut catalog = CATALOG.lock().map_err(|_| "设备库暂不可用")?;
    if catalog.is_none() {
        *catalog = Some(Catalog::new()?)
    }
    f(catalog.as_mut().ok_or("设备库暂不可用")?)
}

/// Called only by the authenticated update path, never by a profile import.
pub(crate) fn activate_library(
    prepared: &Prepared,
    commit: impl FnOnce() -> Result<()>,
) -> Result<usize> {
    let count = prepared.count();
    let Prepared((parsed, details)) = prepared;
    let reroute = with_state(|state| {
        locked(|lib| {
            let _commit = native::COMMIT.lock().map_err(|_| "设备库暂不可用")?;
            let details = community::merge(details.clone(), lib.details.locals());
            let records = rebind_records(state, &details)?;
            // The caller has staged and verified all files. Atomically switch
            // the version pointer only after the last personal rule check.
            // No fallible operations may follow it inside this transaction.
            let changed = details.compatibility.diff(&lib.details.compatibility);
            let reroute = !changed.is_empty() || records != state.records;
            commit()?;
            lib.publish_delta(state, records, details, Some(&changed));
            lib.rules.clone_from(parsed);
            lib.sessions.retain(|id, _| !changed.contains(id));
            lib.cache.retain(|id, _| !changed.contains(id));
            lib.attempted.retain(|id, _| !changed.contains(id));
            Ok(reroute)
        })
    })?;
    if reroute {
        super::super::notify_change();
    }
    Ok(count)
}

fn rebind_records(state: &State, details: &Details) -> Result<Vec<Record>> {
    let current = engine::snapshot();
    let mut records = state.records.clone();
    for record in &mut records {
        let profile = &mut record.profile;
        profile.retain_personal_target(&details.snapshot);
        // Don't strand a personal profile or silently route it to a different
        // HID interface when either a local or a supplied entry appears.
        let key = engine::key(profile.ids());
        let bound = profile.layout().library_rule.is_some();
        let available = details.snapshot.configs.contains_key(&key);
        let lost_target = bound && current.configs.contains_key(&key) && !available;
        let ambiguous = !bound
            && available
            && !details
                .snapshot
                .schedules()
                .inputs
                .contains_key(&profile.ids());
        if lost_target || ambiguous {
            return Err("设备型号、版本或规则状态已变化".into());
        }
    }
    Ok(records)
}

impl Catalog {
    fn publish(&mut self, state: &mut State, records: Vec<Record>, details: Details) {
        self.publish_delta(state, records, details, None)
    }
    fn publish_delta(
        &mut self,
        state: &mut State,
        records: Vec<Record>,
        details: Details,
        changed: Option<&BTreeSet<String>>,
    ) {
        let reroute = state.records != records || changed.is_none_or(|delta| !delta.is_empty());
        if state.records != records {
            state.rebind(records);
        }
        models::activate(&details.models, &unbound_products(&state.records));
        if let Some(delta) = changed {
            engine::install_update(details.snapshot.clone(), delta)
        } else {
            engine::install(details.snapshot.clone())
        }
        // Shared transports belong to the newly published snapshot. Even
        // unchanged personal records must see its current routing table.
        if reroute {
            publish_overrides(&state.records);
        } else {
            native::invalidate_editor();
        }
        self.details = details;
    }
}

pub(super) fn compatibility(data: &Value) -> Result<Value> {
    let selected = data["rule"].as_str();
    locked(|lib| {
        let index = &lib.details.compatibility;
        let mut report = json!({"version":lib.details.meta["version"],"changes":lib.details.meta["changes"],
            "capabilities":compat::CAPABILITIES,"issues":index.issues.values().collect::<Vec<_>>()});
        if let Some(id) = selected {
            report["id"] = json!(id);
            report["ruleRevision"] = json!(index.revisions.get(id).copied().unwrap_or(1));
            report["hasPrevious"] =
                json!(index.previous.contains_key(id) || index.archived.contains(id));
        }
        Ok(report)
    })
}
pub(super) fn previous(id: &str) -> Result<String> {
    let (prior, archived) = locked(|lib| {
        Ok((
            lib.details.compatibility.previous.get(id).cloned(),
            lib.details.compatibility.archived.contains(id),
        ))
    })?;
    if let Some(text) = prior {
        return Ok(text.to_string());
    }
    if archived && let Some(raw) = compat::old_from_bundle(id)? {
        return Ok(raw);
    }
    Err("设备库规则不存在".into())
}
pub(super) fn check_import(v: &mut Value) -> Result<()> {
    compat::check_import(v)
}
pub(super) fn requirements(v: &Value) -> Value {
    json!(compat::requirements(v))
}
pub(super) fn info() -> Result<Value> {
    info_for(None)
}

// A single file export or edit should not allocate an entire directory of
// JSON rows. Use the same conversion and ownership logic for both views.
pub(super) fn info_for(only: Option<&str>) -> Result<Value> {
    let owned = personal()?;
    locked(|lib| {
        let mut info = lib.details.meta.clone();
        let mut rows = Vec::with_capacity(if only.is_some() {
            1
        } else {
            lib.rules.len() + lib.details.snapshot.configs.len()
        });
        let selected = match only {
            None => lib.rules.as_slice(),
            Some(id) => lib.rule(id).map_or(&[][..], std::slice::from_ref),
        };
        for r in selected {
            let (v, p) = r.profile.ids();
            rows.push(json!({
                "name":r.profile.name,"product":format!("{v:04X}:{p:04X}"),"id":r.id,
                "release":format!("{:04X}",r.release),"enabled":!lib.disabled.contains(&r.id),
                "personal":owned.contains(&(v,p)), "issue":r.review.as_ref().map(|a|a.issue),
                "query":r.profile.layout().has_query()
            }));
        }
        let binding = |pair: &Product, b: &models::Binding| {
            json!({
                "name":b.name,"product":b.product,"engine":b.engine(),"personal":owned.contains(pair)
            })
        };
        let adapter = |id: &str, a: &engine::Adapter| {
            let personal = models::pair(id).is_some_and(|pair| owned.contains(&pair));
            let mut row =
                json!({"id":id,"name":a.name,"engine":a.adapter,"product":id,"personal":personal});
            // Search the in-memory routing index only. A vendor scope is a
            // reference for the user, never a new binding or a probe target.
            if let Some(vid) = id.strip_suffix(":*") {
                row["vendorScope"] = json!({"vid":vid});
            } else if let Some(w) = lib
                .details
                .snapshot
                .configs
                .get(id)
                .and_then(|cfg| cfg.wireless.as_deref())
                && let Some(d) = &w.discovery
                && let Some(vid) = d.vendor
                && !d.excluded_vendors.contains(&vid)
            {
                let mut scope = json!({"vid":format!("{vid:04X}")});
                if !d.excluded_products.is_empty() {
                    let except: Vec<_> = d
                        .excluded_products
                        .iter()
                        .filter(|&&n| n >> 16 == u32::from(vid))
                        .map(|&n| format!("{vid:04X}:{:04X}", n as u16))
                        .collect();
                    scope["except"] = json!(except);
                }
                // A single layout is useful to compare with a HID descriptor.
                // Do not flatten alternatives into a fictitious requirement.
                let layout = match (d.layouts.as_slice(), w.routes.as_slice()) {
                    ([l], []) => Some(l),
                    ([], [r]) if r.layouts.len() == 1 => r.layouts.first(),
                    _ => None,
                };
                if let Some(l) = layout {
                    scope["layout"] = json!(l);
                }
                row["vendorScope"] = scope;
            }
            // System transports are in the routing index. No lazy per-HID
            // files need to be opened just to search by model or product ID.
            if a.adapter == "Windows"
                && let Some(cfg) = lib.details.snapshot.configs.get(id)
            {
                let models: Vec<_> = cfg.flows.iter().filter_map(|f| f.serial_model()).collect();
                if !models.is_empty() {
                    row["serialModels"] = json!(models)
                }
                let mut hardware = Vec::new();
                for flow in &cfg.flows {
                    flow.hardware_models(&mut hardware);
                }
                if !hardware.is_empty() {
                    hardware.sort_unstable();
                    hardware.dedup();
                    row["hardwareModels"] = json!(hardware);
                }
            }
            row
        };
        let adapters = &lib.details.snapshot.adapters;
        if let Some(id) = only {
            if let Some(a) = adapters.get(id) {
                rows.push(adapter(id, a));
            } else if let Some(pair) = models::pair(id)
                && let Some(b) = lib.details.models.get(&pair)
            {
                rows.push(binding(&pair, b));
            }
        } else {
            let mut bindings: Vec<_> = lib.details.models.iter().collect();
            bindings.sort_by_key(|(_, b)| (b.generic_name(), &b.name));
            rows.extend(bindings.into_iter().map(|(pair, b)| binding(pair, b)));
            rows.extend(adapters.iter().map(|(id, a)| adapter(id, a)));
        }
        for row in &mut rows {
            if let Some(id) = row["id"].as_str().or(row["product"].as_str()) {
                let index = &lib.details.compatibility;
                let mut labels = lib
                    .details
                    .search_names
                    .get(id)
                    .cloned()
                    .unwrap_or_default();
                if let Some(extra) = index.aliases.get(id) {
                    for label in extra {
                        if !labels.iter().any(|s| s.eq_ignore_ascii_case(label)) {
                            labels.push(label.clone());
                        }
                    }
                }
                let rev = index.revisions.get(id).copied().unwrap_or(1);
                let prior = index.previous.contains_key(id) || index.archived.contains(id);
                let held = index.issues.get(id).cloned();
                if !labels.is_empty() {
                    row["searchNames"] = json!(labels);
                }
                row["ruleRevision"] = json!(rev);
                if prior {
                    row["hasPrevious"] = json!(true);
                }
                if let Some(issue) = held {
                    row["compatibility"] = issue;
                }
            }
        }
        info["rows"] = Value::Array(rows);
        Ok(info)
    })
}

pub(super) fn next_due(started: Instant, fallback: Instant, plan: &QueryPlan) -> Instant {
    locked(|lib| {
        Ok(lib
            .attempted
            .iter()
            .filter_map(|(id, at)| lib.rule(id).map(|r| *at + r.profile.cadence(id, plan)))
            .filter(|due| *due > started)
            .fold(fallback, Instant::min))
    })
    .unwrap_or(fallback)
}
pub(super) fn list() -> Result<Value> {
    locked(|lib| Ok(lib.list()))
}
pub(super) fn toggle(data: &Value) -> Result<Value> {
    let id = data["id"].as_str().ok_or("请选择设备库规则")?;
    let enabled = data["enabled"].as_bool().ok_or("请指定要启用还是停用")?;
    locked(|lib| {
        if lib.rule(id).is_none() {
            return Err("设备库规则不存在".into());
        }
        if enabled != lib.disabled.contains(id) {
            return Ok(lib.list());
        }
        let mut disabled = lib.disabled.clone();
        if enabled {
            disabled.remove(id);
        } else {
            disabled.insert(id.to_owned());
        }
        let bytes = serde_json::to_vec(&disabled).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_STORE {
            return Err("设备库停用列表过大".into());
        }
        atomic_write(PREFERENCES, &bytes)?;
        lib.disabled = disabled;
        native::invalidate();
        lib.forget_runtime(id);
        super::super::notify_change();
        Ok(lib.list())
    })
}

// Called after releasing COMMIT. A delete followed immediately by restore can
// otherwise bypass select_active and keep the old reading for a full interval.
pub(super) fn forget_before(id: &str, changed: Instant) {
    let _ = locked(|lib| {
        lib.forget_before(id, changed);
        Ok(())
    });
}

// Disabled rules remain excluded from experimental probing.
pub(super) fn reserved(pair: Product) -> bool {
    locked(|lib| Ok(lib.details.by_product.contains_key(&pair))).unwrap_or(true)
}

fn active_products(records: &[Record]) -> BTreeSet<Product> {
    records
        .iter()
        .filter(|r| r.enabled)
        .map(|r| r.profile.ids())
        .collect()
}
// Keep exact model metadata available for exporting a library rule even
// while a personal binding replaces its reader. replaced() gates polling.
fn unbound_products(records: &[Record]) -> BTreeSet<Product> {
    records
        .iter()
        .filter(|r| r.enabled && r.profile.layout().library_rule.is_none())
        .map(|r| r.profile.ids())
        .collect()
}

fn personal() -> Result<BTreeSet<Product>> {
    with_state(|s| Ok(active_products(&s.records)))
}

pub(super) fn matching(pair: Product, matches: impl Fn(&Rule) -> bool) -> Option<Rule> {
    if personal().ok()?.contains(&pair) {
        return None;
    }
    locked(|lib| {
        Ok(lib
            .product_rules(pair)
            .find(|r| lib.active(r) && matches(r))
            .cloned())
    })
    .ok()
    .flatten()
}

pub(super) fn enabled() -> Vec<Rule> {
    let Ok(owned) = personal() else {
        return Vec::new();
    };
    locked(|lib| Ok(lib.select_active(&owned, super::super::ignored))).unwrap_or_default()
}

pub(super) fn invalidate(pair: Product) {
    let _ = locked(|lib| {
        lib.sessions.retain(|_, s| s.product() != pair);
        Ok(())
    });
}

// Called with STATE held. Keep the same lock order as activate_library.
pub(super) fn reconcile(records: &[Record]) {
    let owned = active_products(records);
    let _ = locked(|lib| {
        let _commit = native::COMMIT.lock().map_err(|_| "设备库暂不可用")?;
        models::activate(&lib.details.models, &unbound_products(records));
        for rule in &lib.rules {
            if owned.contains(&rule.profile.ids()) {
                lib.cache.remove(&rule.id);
                lib.attempted.remove(&rule.id);
                lib.sessions.remove(&rule.id);
            }
        }
        Ok(())
    });
}

pub(super) fn available(rule: &Rule) -> bool {
    personal().is_ok_and(|owned| !owned.contains(&rule.profile.ids()))
        && locked(|lib| Ok(lib.active(rule))).unwrap_or(false)
}

pub(super) fn read(
    api: &HidApi,
    rule: &Rule,
    deadline: Instant,
    background: bool,
) -> Result<Device> {
    let old = locked(|lib| Ok(lib.sessions.remove(&rule.id)))?;
    let p = &rule.profile;
    let mut seen = BTreeSet::new();
    if candidates(api)
        .into_iter()
        .filter(|c| (c.vendor_id(), c.product_id()) == p.ids())
        .any(|c| c.release_number() != rule.release || !seen.insert(identity(c)))
    {
        return Err("多个接口同时匹配，请仅连接一台目标设备".into());
    }
    let (c, d) = open_report(api, p.layout())?;
    let input = matches!(p.source, Source::Input(_));
    let ty = if input { HidP_Input } else { HidP_Feature };
    if c.release_number() != rule.release
        || d.release != rule.release
        || !d
            .fields(ty)
            .is_some_and(|caps| caps.ids(true).contains(&p.layout().report_id))
        || blocked(c)
        || !available(rule)
        || Instant::now() >= deadline
    {
        return Err("设备型号、版本或规则状态已变化".into());
    }
    if background && p.layout().session_polls().is_some() {
        let (device, next) =
            p.session_round((&rule.id, || available(rule)), api, c, &d, deadline, old)?;
        if let Some(session) = next {
            locked(|lib| {
                if lib.active(rule) {
                    lib.sessions.insert(rule.id.clone(), session);
                }
                Ok(())
            })?;
        }
        return Ok(device.with_hid_identity(c));
    }
    drop(old);
    p.collect(&rule.id, api, c, &d, deadline, || available(rule))
        .map(|v| v.with_hid_identity(c))
}

// Do not open absent products or publish a library rule
// before its first valid reply. Misses never create phantom offline devices.
pub(super) fn due_rules<'a>(
    api: &HidApi,
    rules: &'a [Rule],
    started: Instant,
    plan: &QueryPlan,
    force: crate::hid::Refresh,
    known_ids: &BTreeSet<String>,
    current: impl FnOnce() -> bool,
) -> Vec<(Option<Instant>, &'a Rule)> {
    if rules.is_empty() {
        return Vec::new();
    }
    let readable = candidates(api)
        .into_iter()
        .map(|c| (identity(c), c.release_number()))
        .collect();
    let busy = crate::hid::discovery::unavailable(api)
        .into_iter()
        .map(|e| {
            let (vid, pid) = e.product;
            let (page, usage) = e.collection;
            ((vid, pid, page, usage), e.release)
        })
        .collect();
    let present = Endpoints { readable, busy };
    locked(|lib| {
        if !current() {
            return Ok(Vec::new());
        }
        Ok(lib.due(rules, &present, started, plan, force, known_ids))
    })
    .unwrap_or_default()
}

pub(super) fn poll_one(
    api: &HidApi,
    rule: &Rule,
    started: Instant,
    deadline: Instant,
    known_ids: &BTreeSet<String>,
    stamp: crate::hid::discovery::ReadStamp,
    revision: u64,
) {
    if !stamp.current() || !available(rule) {
        return;
    }
    let policy = super::native::power_policy(&rule.id)
        .or(rule.profile.power_policy)
        .unwrap_or_default();
    let key = format!("custom:{}", rule.id);
    let _scope = crate::hid::traffic::known(rule.profile.ids(), &key, policy);
    let standard = assistant::has_standard_battery(api, rule.profile.ids());
    let result = if standard {
        None
    } else {
        super::transaction::measured(&rule.id, || read(api, rule, deadline, true)).ok()
    };
    let outcome = BatchResult::new(
        result,
        crate::hid::traffic::denied(),
        Instant::now(),
        deadline,
    );
    // Preferences alone do not prove that this rule ever matched.
    let seen = !standard && known_ids.contains(&rule.id);
    let preference =
        outcome.denied && !standard && (seen || crate::hid::traffic::has_preference(&key));
    let _ = locked(|lib| {
        if revision != native::revision() {
            lib.sessions.remove(&rule.id);
            return Ok(());
        }
        let (result, denied) = outcome.resolve(
            &rule.profile,
            &rule.id,
            seen,
            lib.cache.contains_key(&rule.id),
            stamp,
        );
        lib.record_poll(rule, started, result, denied, preference);
        Ok(())
    });
}

pub(super) fn visible(started: Instant, plan: &QueryPlan, known: &BTreeSet<String>) -> Vec<Device> {
    let Ok(owned) = personal() else {
        return Vec::new();
    };
    locked(|lib| {
        Ok(lib
            .rules
            .iter()
            .filter_map(|r| {
                let pair = r.profile.ids();
                let entry = lib.cache.get(&r.id);
                if entry.is_none() && (!known.contains(&r.id) || lib.attempted.contains_key(&r.id))
                {
                    return None;
                }
                if lib.disabled.contains(&r.id)
                    || super::native::deleted(&r.id)
                    || owned.contains(&pair)
                    || super::super::ignored(pair.0, pair.1)
                {
                    return None;
                }
                match entry {
                    Some(entry) => Some(r.profile.cached_row(&r.id, entry, started, plan)),
                    None => r.profile.pending_row(&r.id, known),
                }
            })
            .collect())
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rule() -> Value {
        let profile: Value =
            serde_json::from_str(include_str!("../../../docs/custom-device.example.json")).unwrap();
        json!({"id":"test-only","release":256,"profile":profile})
    }
    fn doc(rules: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({"version":1,"schema":1,"rules":rules})).unwrap()
    }
    fn example_catalog() -> Catalog {
        let (rules, details) = parse(&doc(json!([rule()]))).unwrap();
        Catalog {
            rules,
            details,
            sessions: Default::default(),
            disabled: Default::default(),
            cache: Default::default(),
            attempted: Default::default(),
        }
    }

    #[test]
    fn missing_collection_defers_only_its_known_rule_until_recovery() {
        let mut lib = example_catalog();
        let rules = lib.rules.clone();
        let r = &rules[0];
        let (id, release) = r.endpoint();
        let plan = QueryPlan::default();
        let start = Instant::now();
        let next = start + Duration::from_secs(1);
        let mut ports = Endpoints {
            busy: [r.endpoint()].into(),
            ..Default::default()
        };
        assert!(
            lib.due(&rules, &ports, start, &plan, true.into(), &BTreeSet::new())
                .is_empty()
        );
        assert!(!lib.cache.contains_key(&r.id));
        let known = [r.id.clone()].into();
        let d = r.profile.decode(&r.id, &[1, 170, 69, 0]).unwrap();
        lib.record_poll(r, start, Some(d), false, false);
        for readable in [false, true] {
            if readable {
                ports.readable.insert(r.endpoint());
            }
            assert!(
                lib.due(&rules, &ports, next, &plan, true.into(), &known)
                    .is_empty()
            );
            let row = &lib.cache[&r.id].1;
            assert!(row.poll_deferred && row.replayed && !row.live());
            assert!(!lib.attempted.contains_key(&r.id));
        }
        ports.busy = [(id, release ^ 1)].into();
        assert!(
            lib.due(&rules, &ports, next, &plan, false.into(), &known)
                .is_empty()
        );
        ports.busy.clear();
        assert_eq!(
            lib.due(&rules, &ports, next, &plan, false.into(), &known)
                .len(),
            1
        );
    }

    #[test]
    fn sibling_collection_cannot_hold_a_missing_library_endpoint_or_delay_its_return() {
        let mut lib = example_catalog();
        let rules = lib.rules.clone();
        let r = &rules[0];
        let ((vid, pid, page, usage), release) = r.endpoint();
        let start = Instant::now();
        let now = start + Duration::from_millis(10);
        let known = BTreeSet::from([r.id.clone()]);
        let plan = QueryPlan::default();
        let reading = r.profile.decode(&r.id, &[1, 170, 69, 0]).unwrap();
        for other in [
            ((vid, pid, page, usage ^ 1), release),
            ((vid, pid, page ^ 1, usage), release),
            ((vid, pid, page, usage), release ^ 1),
            ((vid ^ 1, pid, page, usage), release),
            ((vid, pid ^ 1, page, usage), release),
        ] {
            lib.forget_runtime(&r.id);
            lib.record_poll(r, start, Some(reading.clone()), false, false);
            let complete = Endpoints {
                readable: [r.endpoint(), other].into(),
                ..Default::default()
            };
            assert!(
                lib.due(&rules, &complete, now, &plan, false.into(), &known)
                    .is_empty()
            );
            assert!(lib.cache[&r.id].1.live());
            assert!(
                lib.due(
                    &rules,
                    &Endpoints {
                        readable: [other].into(),
                        ..Default::default()
                    },
                    now,
                    &plan,
                    true.into(),
                    &known
                )
                .is_empty()
            );
            assert!(!lib.cache[&r.id].1.connected);
            assert!(lib.attempted.is_empty());
            let pending = lib.due(&rules, &complete, now, &plan, false.into(), &known);
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].0, None);
            assert_eq!(pending[0].1.id, r.id);
        }
    }

    #[test]
    fn library_refresh_then_denied_read_preserves_the_monitor_sample_only() {
        use crate::monitor::{Feed, Monitor};
        let mut lib = example_catalog();
        let r = lib.rules[0].clone();
        let mut m = Monitor::default();
        let reading = r.profile.decode(&r.id, &[1, 170, 57, 1]).unwrap();
        m.receive(Feed::Custom, vec![reading.clone()], 100);
        let start = Instant::now();
        for i in 1..=3 {
            lib.forget_runtime(&r.id);
            let at = start + Duration::from_secs(i);
            let result = r.profile.observed_row(&r.id, None, true, true);
            lib.record_poll(&r, at, result, true, false);
            assert_eq!(lib.attempted[&r.id], at);
            let row = &lib.cache[&r.id].1;
            assert!(row.poll_deferred && row.replayed && !row.live());
            assert!(
                m.receive(Feed::Custom, vec![row.clone()], 100 + i as i64)
                    .is_empty()
            );
            let stored = &m.devices[0];
            assert!(stored.connected && !stored.live() && !stored.charging);
            assert_eq!((stored.percent, stored.cached_at), (57, Some(100)));
            assert!(!m.needs_confirmation(Feed::Custom));
        }
        assert!(r.profile.observed_row(&r.id, None, false, true).is_none());
        assert_eq!(
            r.profile
                .observed_row(&r.id, Some(reading.clone()), true, true),
            Some(reading)
        );
    }

    #[test]
    fn rule_indexes_keep_shared_product_revisions_separate_after_reordering() {
        let first = rule();
        let mut other = rule();
        other["id"] = json!("rev-b");
        other["release"] = json!(257);
        for batch in [json!([first, other]), json!([other, first])] {
            let (rules, details) = parse(&doc(batch)).unwrap();
            let pair = rules[0].profile.ids();
            let lib = Catalog {
                rules,
                details,
                sessions: Default::default(),
                disabled: Default::default(),
                cache: Default::default(),
                attempted: Default::default(),
            };
            assert_eq!(lib.product_rules(pair).count(), 2);
            assert_eq!(lib.product_rules((0, 0)).count(), 0);
            assert_eq!(lib.rule("official-rev-b").unwrap().release, 257);
            assert_eq!(lib.rule("official-test-only").unwrap().release, 256);
            assert!(lib.rule("missing").is_none());
        }
    }
    #[test]
    fn bundled_validation_can_retry_after_repair_but_caches_success() {
        let done = Mutex::new(false);
        for failure in ["missing rule", "wrong digest"] {
            assert_eq!(
                check_once(&done, || Err(failure.into())).unwrap_err(),
                failure
            );
        }
        check_once(&done, || Ok(())).unwrap();
        check_once(&done, || panic!("validated twice")).unwrap();
    }

    #[test]
    fn all_bundled_views_use_the_same_validated_index() {
        let (_, details) = parse(bundled()).unwrap();
        let copy = bundled().to_vec();
        let (_, other) = parse(&copy).unwrap();
        assert!(Arc::ptr_eq(&engine::BASE, &details.snapshot));
        assert!(Arc::ptr_eq(&details.snapshot, &other.snapshot));
        assert!(Arc::ptr_eq(&details.models, &other.models));
        let configs = &details.snapshot.configs;
        for (id, a) in &details.snapshot.adapters {
            assert!(a.templates.is_empty());
            assert!(Arc::ptr_eq(&a.config, configs.shared(id).unwrap()));
        }
        for b in details.models.values() {
            assert!(b.templates.is_empty());
            assert!(Arc::ptr_eq(&b.config, configs.shared(&b.product).unwrap()));
        }
    }
    #[test]
    fn library_detach_preserves_only_known_rows_and_allows_fast_reattach() {
        use crate::monitor::{Feed, Monitor};
        let mut lib = example_catalog();
        let r = lib.rules[0].clone();
        let start = Instant::now();
        lib.detached(&r, start, false);
        assert!(lib.cache.is_empty());
        let mut m = Monitor::default();
        let mut live = r.profile.offline_row(&r.id);
        live.connected = true;
        live.percent = 69;
        m.receive(Feed::Custom, vec![live.clone()], 100);
        assert!(r.profile.observed_row(&r.id, None, false, false).is_none());
        assert!(
            r.profile
                .observed_row(&r.id, None, true, true)
                .unwrap()
                .poll_deferred
        );
        lib.record_poll(
            &r,
            start,
            r.profile.observed_row(&r.id, None, true, false),
            false,
            false,
        );
        assert!(lib.attempted.contains_key(&r.id));
        m.receive(Feed::Custom, vec![lib.cache[&r.id].1.clone()], 103);
        lib.detached(&r, start + Duration::from_secs(6), true);
        assert!(!lib.attempted.contains_key(&r.id));
        m.receive(Feed::Custom, vec![lib.cache[&r.id].1.clone()], 106);
        assert!(!m.devices[0].connected);
        assert_eq!(
            (m.devices[0].percent, m.devices[0].cached_at),
            (69, Some(100))
        );
        live.percent = 68;
        m.receive(Feed::Custom, vec![live], 107);
        assert_eq!(m.minimum(), Some(68));
        // An older enumeration cannot erase a later detachment marker.
        lib.detached(&r, start, false);
        assert!(lib.cache.contains_key(&r.id));
        lib.record_poll(&r, start, Some(m.devices[0].clone()), false, false);
        assert!(!lib.cache[&r.id].1.connected);
        assert!(!lib.attempted.contains_key(&r.id));
        lib.detached(&r, start + Duration::from_secs(8), false);
        assert!(lib.cache.is_empty());
    }

    #[test]
    fn immediate_restore_drops_old_deadlines_but_keeps_a_newer_sample() {
        let mut lib = example_catalog();
        let r = lib.rules[0].clone();
        let changed = Instant::now();
        let reading = r.profile.decode(&r.id, &[1, 170, 63, 0]).unwrap();
        lib.record_poll(&r, changed, Some(reading.clone()), false, false);
        lib.forget_before(&r.id, changed);
        assert!(lib.cache.is_empty() && lib.attempted.is_empty());
        let later = changed + Duration::from_secs(1);
        lib.record_poll(&r, later, Some(reading), false, false);
        lib.forget_before(&r.id, changed);
        assert_eq!(lib.attempted[&r.id], later);
        assert_eq!(lib.cache[&r.id].1.percent, 63);
    }

    #[test]
    fn inactive_library_rules_drop_samples_and_deadlines_before_resume() {
        let mut lib = example_catalog();
        let r = lib.rules[0].clone();
        for cause in ["ignored", "owned", "disabled"] {
            lib.record_poll(
                &r,
                Instant::now(),
                Some(Device {
                    percent: 72,
                    ..Default::default()
                }),
                false,
                false,
            );
            assert!(lib.cache.contains_key(&r.id) && lib.attempted.contains_key(&r.id));
            let mut owned = BTreeSet::new();
            if cause == "owned" {
                owned.insert(r.profile.ids());
            }
            if cause == "disabled" {
                lib.disabled.insert(r.id.clone());
            }
            assert!(
                lib.select_active(&owned, |_, _| cause == "ignored")
                    .is_empty()
            );
            lib.disabled.clear();
            assert_eq!(lib.select_active(&BTreeSet::new(), |_, _| false).len(), 1);
            assert!(lib.cache.is_empty() && lib.attempted.is_empty());
        }
    }

    #[test]
    fn denied_library_query_never_creates_unknown_devices_or_renews_a_sample() {
        let mut lib = example_catalog();
        let rule = lib.rules[0].clone();
        let plan = QueryPlan::default();
        let at = Instant::now();
        lib.record_poll(&rule, at, None, true, false);
        assert!(lib.cache.is_empty());
        lib.record_poll(&rule, at, None, true, true);
        let row = |lib: &Catalog, time| {
            rule.profile
                .cached_row(&rule.id, &lib.cache[&rule.id], time, &plan)
        };
        let mut restored = row(&lib, at);
        assert!(!restored.connected && !restored.replayed && !restored.name.is_empty());
        restored.connected = true;
        restored.percent = 54;
        lib.record_poll(&rule, at, Some(restored), false, false);
        assert!(row(&lib, at).live());
        let next = at + Duration::from_secs(60);
        let outcome = BatchResult::new(Some(row(&lib, at)), false, next, next);
        let (late, deferred) = outcome.resolve(
            &rule.profile,
            &rule.id,
            true,
            false,
            crate::hid::discovery::ReadStamp::capture(),
        );
        lib.record_poll(&rule, next, late, deferred, false);
        assert!(lib.cache[&rule.id].1.poll_deferred);
        assert_eq!(lib.attempted[&rule.id], next);
        for time in [next, next + Duration::from_secs(180)] {
            let marker = row(&lib, time);
            assert!(marker.replayed && marker.name.is_empty() && !marker.live());
            assert!(marker.inventory_incomplete);
        }
        lib.record_poll(&rule, next, None, false, true);
        assert!(lib.cache.is_empty());
        lib.disabled.insert(rule.id.clone());
        lib.record_poll(&rule, next, None, true, true);
        assert!(lib.cache.is_empty());
    }

    #[test]
    fn library_power_policy_is_scoped_to_its_profile_and_validated() {
        let mut entry = rule();
        entry["profile"]["powerPolicy"] = json!({"mode":"fixed","idleIntervalSec":83});
        let parse_one = |entry: &Value| parse(&doc(json!([entry])));
        let (rules, details) = parse_one(&entry).unwrap();
        let rule = &rules[0];
        assert_eq!(
            details.snapshot.power_policies[&rule.id].idle_interval_sec,
            83
        );
        assert_eq!(
            rule.profile
                .cadence(&rule.id, &QueryPlan::resting(&[]))
                .as_secs(),
            83
        );
        assert_eq!(
            rule.profile
                .cadence(&rule.id, &QueryPlan::default())
                .as_secs(),
            60
        );
        entry["profile"]["powerPolicy"]["idleIntervalSec"] = json!(121);
        assert!(parse_one(&entry).is_err());
    }
    #[test]
    fn signed_extensions_cannot_retarget_or_remove_native_bindings() {
        let mut d: Value = serde_json::from_slice(bundled()).unwrap();
        let n = validate_snapshot(bundled()).unwrap();
        assert!(n >= 671);
        assert!(validate_snapshot(&doc(json!([]))).is_err());
        let mut damaged = d.clone();
        damaged["rules"].as_array_mut().unwrap().remove(0);
        assert!(validate_snapshot(&serde_json::to_vec(&damaged).unwrap()).is_err());
        let mut damaged = d.clone();
        damaged["rules"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["curve"].is_array())
            .unwrap()["curve"][0] = json!(4200);
        assert!(validate_snapshot(&serde_json::to_vec(&damaged).unwrap()).is_err());
        let mut damaged = d.clone();
        damaged["rules"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["templates"]["King"].is_object())
            .unwrap()["templates"]["King"]["request"][0] = json!(0);
        assert!(validate_snapshot(&serde_json::to_vec(&damaged).unwrap()).is_err());
        let rows = d["rules"].as_array_mut().unwrap();
        rows.push(
            json!({"product":"342D:BEEF","name":"Fixture","driver":{"type":"Sonix","interface":2}}),
        );
        assert!(validate_snapshot(&d.to_string().into_bytes()).is_err());
        let donor = d["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["product"] == "342D:E479")
            .unwrap()
            .clone();
        d["rules"][n]["config"] = donor["config"].clone();
        d["rules"][n]["config"]["endpoints"][0]["interface"] = json!(2);
        d["rules"][n]["templates"] = donor["templates"].clone();
        assert_eq!(
            validate_snapshot(&d.to_string().into_bytes()).unwrap(),
            n + 1
        );
        d["rules"][n]["product"] = json!("1234:BEEF");
        assert!(validate_snapshot(&d.to_string().into_bytes()).is_err());
    }

    #[test]
    fn signed_snapshot_can_add_a_complete_private_hid_transaction() {
        let mut d: Value = serde_json::from_slice(bundled()).unwrap();
        let rows = d["rules"].as_array_mut().unwrap();
        let mut row = rows
            .iter()
            .find(|r| r["id"] == "1038:230A")
            .unwrap()
            .clone();
        row["id"] = json!("F978:10EF");
        row["config"]["flows"][0]["key"] = json!("fixture:10EF");
        rows.push(row);
        let i = rows.len() - 1;
        assert_eq!(
            validate_snapshot(&d.to_string().into_bytes()).unwrap(),
            i + 1
        );
        d["rules"][i]["config"]["flows"][0]["page"] = json!(1);
        assert!(validate_snapshot(&d.to_string().into_bytes()).is_err());
    }
    #[test]
    fn signed_library_updates_decoder_fields_with_bounds_checks() {
        let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
        let validate = |d: &Value| validate_snapshot(&serde_json::to_vec(d).unwrap());
        let i = doc["rules"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r["templates"]["QMK"].is_object())
            .unwrap();
        doc["rules"][i]["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        assert_eq!(
            validate(&doc).unwrap(),
            doc["rules"].as_array().unwrap().len()
        );
        let (_, details) = parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let id = doc["rules"][i]["id"]
            .as_str()
            .or(doc["rules"][i]["product"].as_str())
            .unwrap();
        let same = details
            .snapshot
            .per_device
            .iter()
            .find(|(k, w)| k.as_str() != id && w.contains_key("QMK"))
            .unwrap();
        assert_eq!(
            details.snapshot.wire(id, "QMK").unwrap().frames[0].percent,
            5
        );
        assert_eq!(
            details.snapshot.wire(same.0, "QMK").unwrap().frames[0].percent,
            1
        );
        doc["rules"][i]["templates"]["QMK"]["frames"][0]["mask"] = json!(0);
        assert!(validate(&doc).is_err());
        doc["rules"][i]["templates"]["QMK"]["frames"][0]["mask"] = json!(255);
        doc["rules"][i]["templates"]["QMK"]["collection"] = json!("FF00:0001");
        assert!(validate(&doc).is_err());
    }
    #[test]
    fn signed_data_can_tune_readings_but_not_the_polling_route() {
        let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
        let binding = doc["rules"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r["driver"]["type"] == "Mouse" && r["driver"]["wired"] == false)
            .unwrap();
        let profile = json!({"stepPercent":5,"sampleSeconds":20,"chargeSignal":false});
        doc["rules"][binding]["power"] = profile;
        doc["rules"][binding]["powerPolicy"] = json!({"mode":"normal","idleIntervalSec":30});
        let validate = |d: &Value| validate_snapshot(&serde_json::to_vec(d).unwrap());
        assert!(validate(&doc).is_ok());
        for bad in [
            json!({"sampleSeconds":0}),
            json!({"stepPercent":51}),
            json!({"voltageOnly":[[4000,0],[3900,1000]]}),
            json!({"chargeSignal":"yes"}),
            json!({"command":[1]}),
        ] {
            doc["rules"][binding]["power"] = bad;
            assert!(validate(&doc).is_err());
        }
        doc["rules"][binding]["power"] = json!({});
        doc["rules"][binding]["driver"]["wired"] = json!(true);
        assert!(validate(&doc).is_err());
    }
    #[test]
    fn a_paused_personal_draft_does_not_claim_its_product() {
        let r: Rule = serde_json::from_value(rule()).unwrap();
        let mut draft = Record {
            id: "a".into(),
            enabled: false,
            profile: r.profile,
        };
        assert!(active_products(std::slice::from_ref(&draft)).is_empty());
        draft.enabled = true;
        assert!(active_products(std::slice::from_ref(&draft)).contains(&draft.profile.ids()));
    }
    #[test]
    fn model_index_matches_downloaded_library_and_only_enriches_real_entries() {
        let names = &base().unwrap().1.search_names;
        let (_, download) =
            decode(bundled(), false, |s| std::borrow::Cow::Owned(s.to_owned())).unwrap();
        assert_eq!(names.len(), download.search_names.len());
        for (id, labels) in names.iter() {
            assert_eq!(Some(labels), download.search_names.get(id), "{id}");
        }
        let mut seen = BTreeSet::new();
        for line in include_str!("../../../device-library/legacy-model-names.tsv")
            .lines()
            .filter(|_| download.meta["version"].as_u64().unwrap() <= 10)
        {
            let (id, label) = line.split_once('\t').unwrap();
            assert!(
                (models::pair(id).is_some() || id.ends_with(":*")) && valid_label(label, 128),
                "{line}"
            );
            assert!(seen.insert((id, label.to_lowercase())), "{line}");
            assert!(
                names
                    .get(id)
                    .is_some_and(|v| v.iter().any(|s| s.eq_ignore_ascii_case(label))),
                "{line}"
            );
        }
        for (id, label) in [
            ("373B:1211", "ATK A9 Ultimate 3.0"),
            ("5253:1020", "MCHOSE K7 Ultra"),
            ("5253:1020", "MCHOSE AX5 V2"),
            ("24AE:1851", "Rapoo Gaming VT1"),
            ("1D57:FA60", "Inphic IN6"),
            ("0B0E:*", "Jabra Link 380"),
            ("1D57:FA60", "Delux M900 Pro"),
            ("3554:FB56", "VGN Dragonfly F2 Master+"),
            ("3151:402D", "Attack Shark R3"),
            ("19F5:3247", "NuPhy Air75 V2"),
            ("373B:114A", "VGN Dragonfly F1 V2 Plus NK"),
            ("0C45:FEFE", "AJAZZ AK980 Pro"),
        ] {
            let info = info_for(Some(id)).unwrap();
            let row = &info["rows"][0];
            assert_eq!(row["product"], id);
            assert!(
                row["searchNames"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n == label),
                "{label}"
            );
        }
        // A name from a ticket with different collections must not make a
        // foreign protocol look suitable for that model.
        for (id, unrelated) in [
            ("248A:5B4A", "Sades Raiden Pro"),
            ("089D:062F", "Dawg Slay 50"),
            ("05AC:024F", "CMK87"),
        ] {
            assert!(
                !names
                    .get(id)
                    .is_some_and(|v| v.iter().any(|name| name == unrelated))
            );
        }
    }
    #[test]
    fn search_projection_respects_pid_and_skips_exclusions_and_payloads() {
        let cfg = json!({
            "radio":{"names":{"0031":"Own model", "0032":"Wrong model"}},
            "flows":[{"name":"Receiver","models":[[5,"internal","Mouse A"]],
                "models16":[[49,"Own cable"],[50,"Other cable"]],
                "bus":{"models":[[0,"Default device","mouse"],[54,"Unrelated headset","headset"]]},
                "exclude":["Blocked"],"steps":[{"pipe":{"title":"Debug"}}]}],
            "endpoints":[{"names":[[49,"Mouse B"], [50,"Mouse C"]]}],
            "wireless":{"slots":{"parts":[{"name":"Mouse A"}]}}
        });
        assert_eq!(
            crate::library_files::files::search_names(&cfg, "Receiver", "1234:0031"),
            [
                "Mouse A",
                "Own cable",
                "Default device",
                "Own model",
                "Mouse B"
            ]
        );
    }
    #[test]
    fn vendor_discovery_is_searchable_without_claiming_an_exact_product() {
        let data = info_for(Some("auto:ajazz-3151")).unwrap();
        let row = &data["rows"][0];
        assert_eq!(row["vendorScope"]["vid"], "3151");
        assert_eq!(row["vendorScope"]["layout"]["page"], 0xffff);
        assert_eq!(row["vendorScope"]["layout"]["usage"], 2);
        assert_eq!(
            row["vendorScope"]["layout"]["sizes"][0],
            json!([2, 65, 4096])
        );
        assert_eq!(row["product"], "auto:ajazz-3151");
        let generic = info_for(Some("3434:*")).unwrap();
        assert_eq!(generic["rows"][0]["vendorScope"]["vid"], "3434");
        for id in ["auto:compx", "3434:D030", "atk-serial"] {
            let data = info_for(Some(id)).unwrap();
            assert!(data["rows"][0]["vendorScope"].is_null(), "{id}");
        }
    }
    #[test]
    fn windows_audio_search_finds_concrete_models_without_turning_filters_into_names() {
        for (id, label) in [
            ("huawei", "huawei freebuds 6"),
            ("jbl", "jbl flip 7"),
            ("beyerdynamic-bhp", "beyerdynamic blue byrd 2"),
            ("soundcore", "Soundcore life q30"),
        ] {
            let info = info_for(Some(id)).unwrap();
            assert!(
                info["rows"][0]["searchNames"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == label)),
                "{id}: {label}"
            );
        }
        let cfg = json!({"flows":[{"name":"Sound","system":{
            "transport":"rfcomm","audio":{"codec":"framed","exact":true,
                "mustContain":"pods","excludeNames":["pro"]},
            "names":["my pods","my pods pro","other","\u{0007}pods"]
        }},{"system":{"transport":"rfcomm","audio":{"codec":"negotiated","prefixMatch":true},
            "names":["wh-","scope 3"]}}]});
        assert_eq!(
            crate::library_files::files::search_names(&cfg, "Sound", "audio"),
            ["my pods"]
        );
    }

    #[test]
    fn windows_products_are_searchable_without_listed_wildcards_or_exceptions() {
        for (id, expected) in [
            ("xbox", "2DC8:2072 8BitDo Ultimate 3 Controller for Xbox"),
            ("gamesir", "3537:1015 GameSir Cyclone Pro"),
            ("hidbatt", "3654:4A55 QCY H3 Pro"),
            ("armorx", "045E:0B12 Armor X Pro"),
        ] {
            let info = info_for(Some(id)).unwrap();
            assert_eq!(info["rows"][0]["hardwareModels"], json!([expected]), "{id}");
        }
    }

    #[test]
    fn serial_products_are_searchable_under_their_installed_rule() {
        let data = info_for(Some("atk-serial")).unwrap();
        let models = data["rows"][0]["serialModels"].as_array().unwrap();
        for pair in ["3206:0861", "3206:0871", "3206:0881", "373B:11CB"] {
            assert!(models.iter().any(|v| v.as_str().unwrap().starts_with(pair)));
        }
    }
    #[test]
    fn downloadable_rules_must_split_to_distinct_files_on_windows() {
        for id in ["nul", "COM1", "lpt3.name", "trailing."] {
            let mut profile = rule();
            profile["id"] = json!(id);
            assert!(validate_library(&doc(json!([profile]))).is_err(), "{id}");
        }
        // The incoming rows have different IDs, but installation would try
        // to create two copies of the same filename on NTFS.
        let mut profile = rule();
        profile["id"] = json!("3547-0411");
        let mut duplicate: Value = serde_json::from_slice(bundled()).unwrap();
        duplicate["rules"].as_array_mut().unwrap().push(profile);
        assert!(Prepared::parse(&serde_json::to_vec(&duplicate).unwrap()).is_err());
    }

    #[test]
    fn empty_library_and_exact_targets() {
        validate_library(bundled()).unwrap();
        assert_eq!(validate_library(&doc(json!([]))).unwrap(), 0);
        assert_eq!(validate_library(&doc(json!([rule()]))).unwrap(), 1);
        let mut other = rule();
        other["id"] = json!("second");
        assert!(validate_library(&doc(json!([other, rule()]))).is_err());
        other["release"] = json!(257);
        assert_eq!(validate_library(&doc(json!([other, rule()]))).unwrap(), 2);
        other["id"] = json!("TEST-ONLY");
        assert!(validate_library(&doc(json!([other, rule()]))).is_err());
    }
    #[test]
    fn disabled_rules_and_replaced_revisions_cannot_publish_stale_results() {
        let (old, _) = parse(&doc(json!([rule()]))).unwrap();
        let previous = old[0].clone();
        assert_eq!(previous.id, "official-test-only");
        let mut next = rule();
        next["release"] = json!(previous.release + 1);
        let (rules, details) = parse(&doc(json!([next]))).unwrap();
        let mut lib = Catalog {
            details,
            sessions: BTreeMap::new(),
            rules,
            disabled: BTreeSet::new(),
            cache: BTreeMap::new(),
            attempted: BTreeMap::new(),
        };
        assert!(!lib.active(&previous));
        assert!(lib.active(&lib.rules[0]));
        lib.disabled.insert(previous.id);
        assert!(!lib.active(&lib.rules[0]));
        assert_eq!(lib.list()[0]["enabled"], false);
    }
    #[test]
    fn strict_library_rejects_untrusted_actions_and_shapes() {
        for (field, value) in [
            ("type", json!("output")),
            ("command", json!([1, 2, 3])),
            ("usagePage", json!(1)),
            ("length", json!(1024)),
        ] {
            let mut bad = rule();
            bad["profile"]["source"][field] = value;
            assert!(validate_library(&doc(json!([bad]))).is_err())
        }
        for (field, value) in [
            ("id", json!("../../file")),
            ("release", json!(0)),
            ("enabled", json!(true)),
        ] {
            let mut bad = rule();
            bad[field] = value;
            assert!(validate_library(&doc(json!([bad]))).is_err())
        }
        assert!(validate_library(br#"{"schema":1,"version":0,"rules":[]}"#).is_err());
    }
}
