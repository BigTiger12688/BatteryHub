//! One signed transfer, one file per rule on disk. Only small proofs are duplicated.
use super::super::{busy, rename_delays, stage_replacement};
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
    crate::library_files::rule_filename(id)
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
    verifier: Option<VerifyingKey>,
    pointers: [Option<Manifest>; 2],
}

impl Cache {
    pub(super) fn read(dir: &Path, key: &VerifyingKey) -> Result<Self, String> {
        let mut seen = false;
        let mut cache = Self {
            verifier: Some(*key),
            ..Self::default()
        };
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
            if !legacy {
                cache.pointers[usize::from(file == BACKUP)] =
                    bytes.is_empty().then(|| manifest.clone());
            }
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

    // More than one client can share a profile. Do not let an older
    // download overwrite a newer commit made during its transfer.
    fn claim(&self, dir: &Path) -> Result<File, String> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
        fs::create_dir_all(dir).map_err(io_error)?;
        let file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(dir.join("library.write.lock"))
            .map_err(io_error)?;
        if let Some(key) = &self.verifier {
            let active = Self::read(dir, key)?;
            if active.floor != self.floor {
                return Err("设备库版本已变化，请重新检查更新。".into());
            }
        }
        Ok(file)
    }

    fn repair_pointers(&self, dir: &Path) {
        if self.pointers.iter().all(|m| m == &self.floor) {
            return;
        }
        let Ok(_writer) = self.claim(dir) else { return };
        for (file, target) in [FLOOR, BACKUP].into_iter().zip(&self.pointers) {
            if target != &self.floor {
                let _ = replace(&dir.join(file), &self.proof);
            }
        }
    }

    pub(super) fn document(&self, dir: &Path) -> Option<Vec<u8>> {
        self.read_document(dir, true)
    }

    pub(super) fn read_document(&self, dir: &Path, migrate: bool) -> Option<Vec<u8>> {
        let m = self.floor.as_ref()?;
        if let Ok(bytes) = m.reassemble(&m.folder(dir)) {
            if migrate {
                self.repair_pointers(dir);
            }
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
        self.store_with(dir, m, proof, bytes, |commit| commit())
    }

    pub(super) fn store_with<T>(
        &self,
        dir: &Path,
        m: &Manifest,
        proof: &[u8],
        bytes: &[u8],
        mut install: impl FnMut(&mut dyn FnMut() -> Result<(), String>) -> Result<T, String>,
    ) -> Result<T, String> {
        m.ensure_current(self.floor.as_ref(), 0)?;
        let _writer = self.claim(dir)?;
        let folder = m.folder(dir);
        let new_folder = !folder.try_exists().map_err(io_error)? && self.floor.as_ref() != Some(m);
        stage_files(dir, &folder, m, bytes)?;
        // Keep one known good predecessor, but never lower the signed
        // version floor when running temporarily from that generation.
        let mut retire = None;
        let mut remember = false;
        if let Some(old) = &self.floor
            && old.version < m.version
            // A direct upgrade can precede migration of a valid legacy
            // packet. Keep that generation before retiring its only copy.
            && (old.reassemble(&old.folder(dir)).is_ok()
                || self.legacy.as_ref().is_some_and(|bytes| {
                    stage_files(dir, &old.folder(dir), old, bytes).is_ok()
                }))
        {
            if let Some(key) = &self.verifier {
                retire = previous(dir, key).filter(|prev| prev.version < old.version);
            }
            remember = true;
        }
        // Only the rename is inside the catalog transaction. Flush the
        // temporary file once. A retry rechecks any edits made during backoff.
        let floor = dir.join(FLOOR);
        let rollback = || {
            if new_folder {
                discard(&folder);
            }
        };
        let temp = stage_replacement(&floor, proof).inspect_err(|_| rollback())?;
        let mut delays = rename_delays();
        let installed = loop {
            let mut retry = false;
            let result = install(&mut || {
                fs::rename(&temp, &floor).map_err(|e| {
                    retry = busy(&e);
                    io_error(e)
                })
            });
            match result {
                Ok(value) => break value,
                Err(error) => {
                    if retry && let Some(delay) = delays.next() {
                        std::thread::sleep(delay);
                        continue;
                    }
                    let _ = fs::remove_file(&temp);
                    rollback();
                    return Err(error);
                }
            }
        };
        // FLOOR is authoritative now. A busy mirror must not undo a
        // successful switch or report failure while the next restart
        // would load this version. Keep recovery files until it is safe.
        let kept = !remember || replace(&dir.join(PREVIOUS), &self.proof).is_ok();
        if replace(&dir.join(BACKUP), proof).is_err() || !kept {
            return Ok(installed);
        }
        if let Some(old) = retire {
            discard(&old.folder(dir));
        }
        for file in LEGACY {
            let _ = fs::remove_file(dir.join(file));
        }
        Ok(installed)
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
    if dest.try_exists().map_err(io_error)? && m.reassemble(dest).is_ok() {
        return Ok(());
    }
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
