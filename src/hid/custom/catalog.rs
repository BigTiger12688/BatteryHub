//! Signed, data-only HID library. The update layer authenticates downloaded
//! bytes before activation. This module also validates the entire document,
//! including every layout, and never merges it into personal profiles.
use super::*;

const BUNDLED: &[u8] = include_bytes!("../../../device-library/library.json");
const PREFERENCES: &str = "official-disabled.json";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema: u32,
    version: u32,
    rules: Vec<Rule>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    pub(super) id: String,
    pub(super) release: u16,
    pub(super) profile: Profile,
}

fn parse(bytes: &[u8]) -> Result<Vec<Rule>> {
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("设备库文件过大".into());
    }
    let mut doc: Document = serde_json::from_slice(bytes).map_err(|_| "设备库格式无效")?;
    if doc.schema != 1 || doc.version == 0 || doc.rules.len() > 2048 {
        return Err("设备库版本或规则数量无效".into());
    }
    let mut ids = BTreeSet::new();
    let mut targets = BTreeSet::new();
    for rule in &mut doc.rules {
        rule.profile.validate()?;
        if rule.profile.layout().has_query() {
            return Err("厂商查询仅可在个人配置中经本机确认后启用".into());
        }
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
    }
    Ok(doc.rules)
}

pub fn validate_library(bytes: &[u8]) -> Result<usize> {
    parse(bytes).map(|rules| rules.len())
}

struct Catalog {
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
        Ok(Self {
            rules: parse(BUNDLED)?,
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
    fn active(&self, rule: &Rule) -> bool {
        !self.disabled.contains(&rule.id) && self.rules.contains(rule)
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
pub fn activate_library(bytes: &[u8]) -> Result<usize> {
    let parsed = parse(bytes)?;
    let n = locked(|lib| {
        lib.rules = parsed;
        lib.cache.clear();
        lib.attempted.clear();
        Ok(lib.rules.len())
    })?;
    super::super::notify_change();
    Ok(n)
}

pub(super) fn list() -> Result<Value> {
    locked(|lib| Ok(lib.list()))
}
pub(super) fn toggle(data: &Value) -> Result<Value> {
    let id = data["id"].as_str().ok_or("请选择设备库规则")?;
    let enabled = data["enabled"].as_bool().ok_or("请指定要启用还是停用")?;
    let list = locked(|lib| {
        if !lib.rules.iter().any(|rule| rule.id == id) {
            return Err("设备库规则不存在".into());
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
        lib.cache.remove(id);
        lib.attempted.remove(id);
        Ok(lib.list())
    })?;
    super::super::notify_change();
    Ok(list)
}

// Disabled rules remain excluded from experimental probing.
pub(super) fn reserved(pair: Product) -> bool {
    locked(|lib| Ok(lib.rules.iter().any(|r| r.profile.ids() == pair))).unwrap_or(true)
}

fn personal() -> Result<BTreeSet<Product>> {
    with_state(|s| Ok(s.records.iter().map(|r| r.profile.ids()).collect()))
}

pub(super) fn enabled() -> Vec<Rule> {
    let Ok(owned) = personal() else {
        return Vec::new();
    };
    locked(|lib| {
        Ok(lib
            .rules
            .iter()
            .filter(|r| {
                let pair = r.profile.ids();
                !lib.disabled.contains(&r.id)
                    && !owned.contains(&pair)
                    && !super::super::ignored(pair.0, pair.1)
            })
            .cloned()
            .collect())
    })
    .unwrap_or_default()
}

pub(super) fn available(rule: &Rule) -> bool {
    personal().is_ok_and(|owned| !owned.contains(&rule.profile.ids()))
        && locked(|lib| Ok(lib.active(rule))).unwrap_or(false)
}

pub(super) fn read(api: &HidApi, rule: &Rule, deadline: Instant) -> Result<Device> {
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
    p.collect(&rule.id, api, c, &d, deadline, || available(rule))
}

// Do not open absent products, issue vendor writes or publish a library rule
// before its first valid reply. Misses never create phantom offline devices.
pub(super) fn poll(api: &HidApi, rules: &[Rule], started: Instant, deadline: Instant) {
    let present: BTreeSet<_> = candidates(api)
        .into_iter()
        .map(|c| ((c.vendor_id(), c.product_id()), c.release_number()))
        .collect();
    let mut pending = locked(|lib| {
        let mut pending = Vec::new();
        for r in rules {
            let pair = r.profile.ids();
            if !present.contains(&(pair, r.release)) {
                lib.cache.remove(&r.id);
                lib.attempted.remove(&r.id);
                continue;
            }
            let time = lib.attempted.get(&r.id).copied();
            if time.is_none_or(|t| t.elapsed().as_secs() >= u64::from(r.profile.interval_sec)) {
                pending.push((time, r))
            }
        }
        Ok(pending)
    })
    .unwrap_or_default();
    pending.sort_by_key(|p| p.0);
    for (_, rule) in pending {
        if Instant::now() >= deadline {
            break;
        }
        let result = if assistant::has_standard_battery(api, rule.profile.ids()) {
            None
        } else {
            read(api, rule, deadline).ok()
        };
        let _ = locked(|lib| {
            if lib.active(rule) {
                lib.attempted.insert(rule.id.clone(), started);
                if let Some(device) = result
                    && Instant::now() < deadline
                {
                    lib.cache.insert(rule.id.clone(), (started, device));
                } else {
                    lib.cache.remove(&rule.id);
                }
            }
            Ok(())
        });
    }
}

pub(super) fn visible(started: Instant) -> Vec<Device> {
    let Ok(owned) = personal() else {
        return Vec::new();
    };
    locked(|lib| {
        Ok(lib
            .rules
            .iter()
            .filter_map(|r| {
                let pair = r.profile.ids();
                let (at, device) = lib.cache.get(&r.id)?;
                (!lib.disabled.contains(&r.id)
                    && !owned.contains(&pair)
                    && !super::super::ignored(pair.0, pair.1)
                    && at.elapsed().as_secs() < u64::from(r.profile.interval_sec))
                .then(|| {
                    let mut row = device.clone();
                    row.replayed = *at != started;
                    row
                })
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
    #[test]
    fn empty_library_and_exact_targets() {
        validate_library(BUNDLED).unwrap();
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
        let mut rules = parse(&doc(json!([rule()]))).unwrap();
        let previous = rules[0].clone();
        assert_eq!(previous.id, "official-test-only");
        rules[0].release += 1;
        let mut lib = Catalog {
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
