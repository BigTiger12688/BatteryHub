//! One signed transfer, one file per rule on disk. Only small proofs are duplicated.
use super::*;
use crate::library_files::files;
use serde_json::value::RawValue;
use std::{fs, io::Write};

const FLOOR: &str = "library.version";
const BACKUP: &str = "library.proof";
const LEGACY: [&str; 2] = ["library.bin", "library.mirror"];

#[derive(Deserialize)]
struct Payload<'a> {
    #[serde(borrow)]
    rules: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct Identity<'a> {
    product: Option<&'a str>,
    id: Option<&'a str>,
}

fn filename(raw: &str) -> Result<String, String> {
    let row: Identity = serde_json::from_str(raw).map_err(|_| "设备库规则无效")?;
    let id = row.product.or(row.id).ok_or("设备库缺少规则标识")?;
    let stem = id.replace(':', "-").replace('*', "any");
    let first = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if stem.len() > 80
        || first.is_empty()
        || stem.ends_with('.')
        || !stem
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && first.as_bytes()[3].is_ascii_digit())
    {
        return Err("设备库规则文件名无效".into());
    }
    Ok(format!("{stem}.json"))
}

fn write_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file = File::create_new(path).map_err(io_error)?;
    file.write_all(data).map_err(io_error)
}

impl Manifest {
    pub(super) fn folder(&self, root: &Path) -> PathBuf {
        root.join(format!(
            "v{}-{}",
            self.version,
            self.sha256.to_ascii_lowercase()
        ))
    }

    fn reassemble(&self, folder: &Path) -> Result<Vec<u8>, String> {
        for dir in [folder.to_owned(), folder.join("rules")] {
            if !dir
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir() && !is_link(&m))
            {
                return Err("设备库目录无效".into());
            }
        }
        let paths = files::paths(folder).map_err(io_error)?;
        if paths.len() != self.count + 1 {
            return Err("设备库规则数量不匹配".into());
        }
        let bytes = files::assemble(folder, &paths).map_err(io_error)?;
        self.check_digest(&bytes)?;
        Ok(bytes)
    }

    fn split(&self, stage: &Path, bytes: &[u8]) -> Result<(), String> {
        // Match scripts/library.mjs verbatim. Parsing and reserializing values
        // would reorder keys and invalidate the original signed byte sequence.
        let text = std::str::from_utf8(bytes).map_err(|_| "设备库编码无效")?;
        let data: Payload = serde_json::from_str(text).map_err(|_| "设备库格式无效")?;
        let (prefix, _) = text.split_once(",\"rules\":[").ok_or("设备库格式无效")?;
        write_new(
            &stage.join("metadata.json"),
            format!("{prefix}}}").as_bytes(),
        )?;
        let rules = stage.join("rules");
        fs::create_dir(&rules).map_err(io_error)?;
        for rule in data.rules {
            let path = rules.join(filename(rule.get())?);
            write_new(&path, rule.get().as_bytes())?;
        }
        // Re-read the actual installed format, including filename ordering.
        self.reassemble(stage)?;
        Ok(())
    }
}

fn is_link(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

// Remove only a directory we created for one generation. Never follow
// junctions or remove unfamiliar entries, including personal profiles.
fn discard(folder: &Path) {
    if !folder
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !is_link(&m))
    {
        return;
    }
    let rules = folder.join("rules");
    if rules
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !is_link(&m))
        && let Ok(items) = fs::read_dir(&rules)
    {
        for item in items.flatten() {
            if item.path().extension().is_some_and(|s| s == "json")
                && item.file_type().is_ok_and(|t| t.is_file())
            {
                let _ = fs::remove_file(item.path());
            }
        }
        let _ = fs::remove_dir(rules);
    }
    let _ = fs::remove_file(folder.join("metadata.json"));
    let _ = fs::remove_dir(folder);
}

#[derive(Default)]
pub(super) struct Cache {
    pub(super) floor: Option<Manifest>,
    proof: Vec<u8>,
    legacy: Option<Vec<u8>>,
}

impl Cache {
    pub(super) fn read(dir: &Path, key: &VerifyingKey) -> Result<Self, String> {
        let mut seen = false;
        let mut cache = Self::default();
        for file in [FLOOR, BACKUP, LEGACY[0], LEGACY[1]] {
            let f = match File::open(dir.join(file)) {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(io_error(e)),
            };
            seen = true;
            let legacy = LEGACY.contains(&file);
            let limit = HEADER + MAX_MANIFEST + if legacy { MAX_DOCUMENT } else { 0 };
            let mut raw = Vec::new();
            f.take((limit + 1) as u64)
                .read_to_end(&mut raw)
                .map_err(io_error)?;
            let Some((manifest, bytes)) = unpack(&raw, key) else {
                continue;
            };
            if let Some(m) = &cache.floor {
                if m.version > manifest.version {
                    continue;
                }
                manifest.ensure_current(Some(m), 0)?;
                if m.version < manifest.version {
                    cache.legacy = None;
                }
            }
            if legacy && cache.legacy.is_none() && manifest.verify(bytes).is_ok() {
                cache.legacy = Some(bytes.to_vec());
            }
            cache.proof = raw[..raw.len() - bytes.len()].to_vec();
            cache.floor = Some(manifest);
        }
        if seen && cache.floor.is_none() {
            return Err("设备库缓存的签名记录均已损坏，无法确认已安装版本。".into());
        }
        Ok(cache)
    }

    pub(super) fn document(&self, dir: &Path) -> Option<Vec<u8>> {
        self.read_document(dir, true)
    }

    pub(super) fn read_document(&self, dir: &Path, migrate: bool) -> Option<Vec<u8>> {
        let m = self.floor.as_ref()?;
        if let Ok(bytes) = m.reassemble(&m.folder(dir)) {
            return Some(bytes);
        }
        let bytes = self.legacy.as_deref()?;
        // A read-only profile must not lose a previously verified library.
        if migrate {
            let _ = self.store(dir, m, &self.proof, bytes);
        }
        Some(bytes.to_vec())
    }

    pub(super) fn store(
        &self,
        dir: &Path,
        m: &Manifest,
        proof: &[u8],
        bytes: &[u8],
    ) -> Result<(), String> {
        m.ensure_current(self.floor.as_ref(), 0)?;
        stage_files(dir, &m.folder(dir), m, bytes)?;
        // Keep one known good predecessor, but never lower the signed
        // version floor when running temporarily from that generation.
        let mut retire = None;
        if let Some(old) = &self.floor
            && old.version < m.version
            // A direct upgrade can precede migration of a valid legacy
            // packet. Keep that generation before retiring its only copy.
            && (old.reassemble(&old.folder(dir)).is_ok()
                || self.legacy.as_ref().is_some_and(|bytes| {
                    stage_files(dir, &old.folder(dir), old, bytes).is_ok()
                }))
        {
            if let Some(key) = key() {
                retire = previous(dir, &key).filter(|prev| prev.version < old.version);
            }
            replace(&dir.join(PREVIOUS), &self.proof)?;
        }
        // Version pointers change only after the complete generation is readable.
        replace(&dir.join(FLOOR), proof)?;
        replace(&dir.join(BACKUP), proof)?;
        if let Some(old) = retire {
            discard(&old.folder(dir));
        }
        for file in LEGACY {
            let _ = fs::remove_file(dir.join(file));
        }
        Ok(())
    }
}

const PREVIOUS: &str = "library.previous";
pub(super) fn previous(dir: &Path, key: &VerifyingKey) -> Option<Manifest> {
    let mut proof = Vec::new();
    File::open(dir.join(PREVIOUS))
        .ok()?
        .take((HEADER + MAX_MANIFEST + 1) as u64)
        .read_to_end(&mut proof)
        .ok()?;
    let (m, rest) = unpack(&proof, key)?;
    rest.is_empty().then_some(m)
}
pub(super) fn previous_data(
    dir: &Path,
    key: &VerifyingKey,
    base: u32,
    floor: u32,
) -> Option<Verified> {
    let previous = previous(dir, key)?;
    if previous.version <= base || previous.version >= floor {
        return None;
    }
    let data = previous.reassemble(&previous.folder(dir)).ok()?;
    previous.verify(&data).ok()
}
// Indexers may still hold one of the many newly created rule files after
// the shorter single-file backoff. Retry only publication of a new generation.
// Never extend the interval in which an existing generation is being repaired.
fn publish_new(stage: &Path, dest: &Path) -> std::io::Result<()> {
    for attempt in 0..3 {
        match super::super::rename_retry(stage, dest) {
            Err(e)
                if attempt < 2
                    && matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && matches!(dest.try_exists(), Ok(false)) =>
            {
                continue;
            }
            result => return result,
        }
    }
    unreachable!()
}

pub(super) fn stage_files(
    dir: &Path,
    dest: &Path,
    m: &Manifest,
    bytes: &[u8],
) -> Result<(), String> {
    m.check_digest(bytes)?;
    fs::create_dir_all(dir).map_err(io_error)?;
    let stage = dir.join(format!(
        "stage-{:032x}",
        getrandom::u64().map_err(|_| "无法准备更新目录")?
    ));
    fs::create_dir(&stage).map_err(io_error)?;

    let result = m.split(&stage, bytes).and_then(|_| {
        if !dest.try_exists().map_err(io_error)? {
            return publish_new(&stage, dest).map_err(io_error);
        }
        // Never partially delete an existing generation during repair.
        // Windows can refuse a directory rename while one member is busy.
        if m.reassemble(dest).is_ok() {
            return Ok(());
        }
        let meta = dest.symlink_metadata().map_err(io_error)?;
        if !meta.is_dir() || is_link(&meta) {
            return Err("设备库目录无效".into());
        }
        let previous = stage.with_extension("previous");
        super::super::rename_retry(dest, &previous).map_err(io_error)?;
        if let Err(e) = super::super::rename_retry(&stage, dest) {
            super::super::rename_retry(&previous, dest).map_err(io_error)?;
            return Err(io_error(e));
        }
        discard(&previous);
        Ok(())
    });
    discard(&stage);
    result?;
    Ok(())
}

#[test]
fn rule_names_stay_in_the_rules_directory() {
    for value in [
        "../bad", "dir\\bad", "A/B", "nul", "COM1", "LPT3.old", ".hidden", "",
    ] {
        assert!(filename(&serde_json::json!({"id":value}).to_string()).is_err());
    }
    assert_eq!(filename(r#"{"id":"1234:*"}"#).unwrap(), "1234-any.json");
    assert_eq!(
        filename(r#"{"product":"ABCD:0123"}"#).unwrap(),
        "ABCD-0123.json"
    );
}

#[test]
fn locked_generation_is_published_after_transient_indexing_without_rewriting() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!(
        "batteryhub-stage-lock-{}",
        getrandom::u64().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let stage = dir.join("stage");
    let dest = dir.join("published");
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("member"), b"verified").unwrap();
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x02000000) // FILE_FLAG_BACKUP_SEMANTICS opens a directory.
        .open(&stage)
        .unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        drop(handle);
    });
    let result = publish_new(&stage, &dest);
    release.join().unwrap();
    result.unwrap();
    assert_eq!(fs::read(dest.join("member")).unwrap(), b"verified");
    fs::remove_file(dest.join("member")).unwrap();
    fs::remove_dir(dest).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn transient_windows_read_lock_does_not_break_proof_publication() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("batteryhub-lock-{}", getrandom::u64().unwrap()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("library.version");
    fs::write(&path, b"old").unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let unlock = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(75));
        drop(locked);
    });
    replace(&path, b"new").unwrap();
    unlock.join().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
