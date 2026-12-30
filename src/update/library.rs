//! The device library is data, never an executable or a firmware package.
//! The fixed channel is independent of the app release feed.

use super::sources::{self, Source};
use super::{REPO, TransferGuard, io_error, parse_key, replace, transfer, unhex};
use crate::hid::custom::{Prepared, activate_library};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

#[cfg(test)]
use crate::library_files::bundled;
const PUBLIC_KEY: Option<&str> = option_env!("BATTERYHUB_LIBRARY_PUBLIC_KEY");
use crate::library_files::files::MAX_DOCUMENT;
const MAX_MANIFEST: usize = 2048;
const HEADER: usize = 4 + 64;
mod cache;
use cache::Cache;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Status {
    pub version: u32,
    pub count: usize,
    pub updated: bool,
    pub configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    version: u32,
    length: usize,
    count: usize,
    sha256: String,
}

#[cfg(test)]
#[derive(Deserialize)]
struct Version {
    version: u32,
}

fn key() -> Option<VerifyingKey> {
    parse_key(PUBLIC_KEY?)
}

struct Verified {
    version: u32,
    count: usize,
    snapshot: Prepared,
}
fn document(bytes: &[u8]) -> Result<Verified, String> {
    let snapshot = Prepared::parse(bytes)?;
    Ok(Verified {
        version: snapshot.version(),
        count: snapshot.count(),
        snapshot,
    })
}

fn bundled_status() -> Status {
    let (version, count, _, _) = crate::library_files::identity();
    Status {
        version,
        count,
        updated: false,
        configured: key().is_some(),
    }
}
fn current() -> &'static Mutex<Status> {
    static ACTIVE: OnceLock<Mutex<Status>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(bundled_status()))
}

/// No file or network access in the snapshot path.
pub fn status() -> Status {
    *current().lock().unwrap_or_else(|p| p.into_inner())
}

fn activate(verified: Verified) -> Result<Status, String> {
    activate_with(&verified, || Ok(()))
}

fn activate_with(
    verified: &Verified,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<Status, String> {
    let mut next = Status {
        version: verified.version,
        count: verified.count,
        updated: false,
        configured: key().is_some(),
    };
    // Conflict checks against personal rules still run under the state lock.
    activate_library(&verified.snapshot, commit)?;
    let mut active = current().lock().unwrap_or_else(|p| p.into_inner());
    let changed = active.version != next.version;
    *active = next;
    next.updated = changed;
    Ok(next)
}

impl Manifest {
    fn signed(bytes: &[u8], signature: &[u8], key: &VerifyingKey) -> Result<Self, String> {
        if !(1..=MAX_MANIFEST).contains(&bytes.len()) {
            return Err("设备库清单大小无效。".into());
        }
        let sig = Signature::from_slice(signature).map_err(|_| "设备库签名长度错误。")?;
        key.verify_strict(bytes, &sig)
            .map_err(|_| "设备库清单签名无效。")?;
        let m: Self = serde_json::from_slice(bytes).map_err(|_| "设备库清单格式错误。")?;
        if m.schema != 1
            || m.version == 0
            || m.count > m.length
            || !(1..=MAX_DOCUMENT).contains(&m.length)
            || unhex::<32>(&m.sha256).is_none()
        {
            return Err("设备库清单字段无效。".into());
        }
        Ok(m)
    }

    fn check_digest(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() != self.length
            || Some(<[u8; 32]>::from(Sha256::digest(bytes))) != unhex(&self.sha256)
        {
            return Err("设备库文件长度或 SHA-256 校验失败。".into());
        }
        Ok(())
    }

    fn verify(&self, bytes: &[u8]) -> Result<Verified, String> {
        self.check_digest(bytes)?;
        let result = document(bytes)?;
        if result.version != self.version || result.snapshot.signed_count() != self.count {
            return Err("设备库内容与已签名清单不匹配。".into());
        }
        Ok(result)
    }

    fn ensure_current(&self, floor: Option<&Self>, active: u32) -> Result<(), String> {
        if self.version < active || floor.is_some_and(|m| self.version < m.version) {
            return Err("拒绝安装旧版设备库。".into());
        }
        if floor.is_some_and(|m| self.version == m.version && self != m) {
            return Err("设备库同一版本出现了不同内容。".into());
        }
        Ok(())
    }
}

// One little-endian manifest length, 64-byte detached signature, raw manifest
// and, for migration only, the legacy payload. No JSON reserialization.
fn header(manifest: &[u8], signature: &[u8]) -> Vec<u8> {
    [
        &(manifest.len() as u32).to_le_bytes()[..],
        signature,
        manifest,
    ]
    .concat()
}

fn unpack<'a>(packet: &'a [u8], key: &VerifyingKey) -> Option<(Manifest, &'a [u8])> {
    let size = u32::from_le_bytes(packet.get(..4)?.try_into().ok()?) as usize;
    if size > MAX_MANIFEST {
        return None;
    }
    let manifest =
        Manifest::signed(packet.get(HEADER..HEADER + size)?, &packet[4..HEADER], key).ok()?;
    Some((manifest, &packet[HEADER + size..]))
}

fn directory() -> PathBuf {
    crate::monitor::data_dir().join("updates/device-library")
}

// Keep disk operations and activation ordered, without blocking snapshots or
// holding the catalog mutex during network requests.
static WRITER: Mutex<()> = Mutex::new(());

/// Load the built-in catalog or a newer authenticated cached copy, offline.
pub fn load() -> Result<Status, String> {
    load_catalog(true)
}

/// A long-lived MCP process sees newly signed rules without triggering an
/// update, migrating cache files, or reloading thousands of unchanged rules.
pub(crate) fn assistant_snapshot() -> Result<Status, String> {
    load_catalog(false)
}

fn load_catalog(migrate: bool) -> Result<Status, String> {
    let _guard = WRITER.lock().map_err(|_| "设备库暂不可用。")?;
    let base = if migrate {
        crate::library_files::verify_startup().map_err(|e| e.to_string())?;
        bundled_status()
    } else {
        status()
    };
    crate::hid::custom::refresh_local()?;
    let Some(key) = key() else {
        return Ok(base);
    };
    let dir = directory();
    let cache = Cache::read(&dir, &key)?;
    let Some(m) = cache.floor.as_ref() else {
        return Ok(status());
    };
    if m.version <= base.version {
        return Ok(status());
    }
    m.ensure_current(None, status().version)?;
    restore(
        &cache,
        &dir,
        &key,
        m,
        migrate,
        base.version.max(status().version),
        |data| activate(data).map(|_| ()),
    )?;
    Ok(status())
}

fn restore(
    cache: &Cache,
    dir: &Path,
    key: &VerifyingKey,
    manifest: &Manifest,
    migrate: bool,
    active: u32,
    mut apply: impl FnMut(Verified) -> Result<(), String>,
) -> Result<(), String> {
    let loaded = cache
        .read_document(dir, migrate)
        .ok_or_else(|| "设备库缓存已损坏，请重新下载已签名的设备库。".to_owned())
        .and_then(|bytes| manifest.verify(&bytes))
        .and_then(&mut apply);
    if loaded.is_err()
        && let Some(previous) = cache::previous_data(dir, key, active, manifest.version)
    {
        // A different installed client may know transports we cannot read.
        // Recover only an independently verified, compatible predecessor.
        // Preserve the signed floor and surface the original update error.
        let _ = apply(previous);
    }
    loaded
}

fn library_path(file: &str) -> String {
    format!("/{REPO}/{}/{file}", sources::LIBRARY_CHANNEL)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u8,
    manifest: String,
    signature: String,
}

struct Signed {
    manifest: Manifest,
    proof: Vec<u8>,
}

impl Signed {
    fn parse(bytes: &[u8], key: &VerifyingKey) -> Result<Self, String> {
        let index: Index = serde_json::from_slice(bytes).map_err(|_| "设备库清单格式错误。")?;
        if index.schema != 1 {
            return Err("设备库清单字段无效。".into());
        }
        let sig = unhex::<64>(&index.signature).ok_or("设备库签名长度错误。")?;
        Self::verify(index.manifest.as_bytes(), &sig, key)
    }

    fn verify(raw: &[u8], sig: &[u8], key: &VerifyingKey) -> Result<Self, String> {
        Ok(Self {
            manifest: Manifest::signed(raw, sig, key)?,
            proof: header(raw, sig),
        })
    }

    fn newest(a: Self, b: Self) -> Result<Self, String> {
        if a.manifest.version == b.manifest.version && a.manifest != b.manifest {
            return Err("设备库同一版本出现了不同内容。".into());
        }
        Ok(if a.manifest.version >= b.manifest.version {
            a
        } else {
            b
        })
    }
}

fn signed_index(key: VerifyingKey, guard: &TransferGuard<'_>) -> Result<Option<Signed>, String> {
    guard.checkpoint()?;
    let result = sources::race(
        move |source| {
            source
                .index(true)?
                .map(|bytes| Signed::parse(&bytes, &key))
                .transpose()
        },
        Signed::newest,
    );
    guard.checkpoint()?;
    match result? {
        Some(index) => Ok(Some(index)),
        // Only use detached files from this same format-specific directory.
        None => {
            let fetch = |file: &str, max| guard.get(sources::RAW, &library_path(file), max, false);
            let Some(raw) = fetch("manifest.json", MAX_MANIFEST)? else {
                return Ok(None);
            };
            let signature = fetch("manifest.json.sig", 64)?.ok_or("缺少设备库清单签名。")?;
            Signed::verify(&raw, &signature, &key).map(Some)
        }
    }
}

fn download_document(
    manifest: &Manifest,
    mut read: impl FnMut(Source) -> Result<Vec<u8>, String>,
) -> Result<(Vec<u8>, Verified), String> {
    let attempt = |bytes: Vec<u8>| manifest.verify(&bytes).map(|status| (bytes, status));
    read(Source::R2)
        .and_then(attempt)
        .or_else(|_| read(Source::GitHub).and_then(attempt))
}

/// Check metadata only. Version zero means no public manifest exists.
pub fn check() -> Result<Status, String> {
    check_with(false, &TransferGuard::unrestricted())
}

/// Verify one download, commit independent rule files and hot reload them.
pub fn refresh() -> Result<Status, String> {
    check_with(true, &TransferGuard::unrestricted())
}

// A new installer may ship before the signed feed catches up. Accept
// only a no-op in that case. A cached newer generation or a conflict at
// the signed floor must still fail closed.
fn already_bundled(
    manifest: &Manifest,
    floor: Option<&Manifest>,
    active: u32,
    base: u32,
) -> Result<bool, String> {
    if manifest.version < base && active == base {
        manifest.ensure_current(floor, 0)?;
        return Ok(true);
    }
    manifest.ensure_current(floor, active)?;
    if manifest.version != base {
        return Ok(false);
    }
    let (version, count, length, hash) = crate::library_files::identity();
    if manifest.version != version
        || manifest.count != count
        || manifest.length != length
        || !manifest.sha256.eq_ignore_ascii_case(hash)
    {
        return Err("设备库与同版本内置内容不一致。".into());
    }
    Ok(true)
}

pub fn check_with(install: bool, guard: &TransferGuard<'_>) -> Result<Status, String> {
    guard.checkpoint()?;
    let key = key().ok_or("此构建未配置设备库验证公钥。")?;
    let Some(Signed { manifest, proof }) = signed_index(key, guard)? else {
        return Ok(Status {
            version: 0,
            count: 0,
            updated: false,
            configured: true,
        });
    };
    let _guard = WRITER.lock().map_err(|_| "设备库暂不可用。")?;
    guard.checkpoint()?;
    let dir = directory();
    let cache = Cache::read(&dir, &key)?;
    let active = status();
    let base = bundled_status();
    if already_bundled(
        &manifest,
        cache.floor.as_ref(),
        active.version,
        base.version,
    )? {
        return Ok(active);
    }
    if !install {
        return Ok(Status {
            version: manifest.version,
            count: manifest.count,
            updated: manifest.version > active.version,
            configured: true,
        });
    }
    if cache.floor.as_ref() == Some(&manifest)
        && let Some(bytes) = cache.document(&dir)
    {
        if manifest.version == active.version {
            return Ok(active);
        }
        let verified = manifest.verify(&bytes)?;
        guard.checkpoint()?;
        return activate(verified);
    }
    let (bytes, next) =
        download_document(&manifest, |source| download_from(source, &manifest, guard))?;
    // Never split a verified generation between persistent storage and live
    // activation. Once the commit begins, let both parts finish.
    guard.checkpoint()?;
    cache.store_with(&dir, &manifest, &proof, &bytes, |commit| {
        guard.checkpoint()?;
        activate_with(&next, commit)
    })
}

// A bootstrap copy must match the executable exactly. This path runs
// before catalog initialization, so never call document() or bundled().
pub(crate) fn save_bootstrap(dir: &Path, hash: &str, bytes: &[u8]) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Contents {
        rules: Vec<serde::de::IgnoredAny>,
    }
    let manifest = Manifest {
        schema: 1,
        version: 0,
        length: bytes.len(),
        count: serde_json::from_slice::<Contents>(bytes)
            .map_err(|e| e.to_string())?
            .rules
            .len(),
        sha256: hash.to_owned(),
    };
    cache::stage_files(dir, &dir.join(hash), &manifest, bytes)
}

pub(crate) fn fetch_bootstrap(hash: &str) -> Result<Vec<u8>, String> {
    let signed = signed_index(
        key().ok_or("Missing verification key")?,
        &TransferGuard::unrestricted(),
    )?
    .ok_or("Missing library")?;
    let manifest = signed.manifest;
    if !manifest.sha256.eq_ignore_ascii_case(hash) {
        return Err("Library does not match this build".into());
    }
    let read = |source| {
        let bytes = download_from(source, &manifest, &TransferGuard::unrestricted())?;
        manifest.check_digest(&bytes)?;
        Ok(bytes)
    };
    read(Source::R2).or_else(|_: String| read(Source::GitHub))
}

fn download_from(
    source: Source,
    manifest: &Manifest,
    guard: &TransferGuard<'_>,
) -> Result<Vec<u8>, String> {
    let (host, path) = match source {
        Source::R2 => {
            let tag = format!("device-library-v{}", manifest.version);
            let (host, path, _) = source.endpoint("device-library", &tag, "library.json");
            (host, path)
        }
        Source::GitHub => (sources::RAW, library_path("library.json")),
    };
    let mut bytes = Vec::new();
    if transfer(host, &path, manifest.length, false, &mut bytes, guard)? {
        Ok(bytes)
    } else {
        Err("缺少设备库文件。".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    // Opt in only. Exercise the real trust root, transport, parser and staging
    // path without touching user settings, personal rules, or the active cache.
    #[test]
    #[ignore = "requires the two public independent library feeds"]
    fn published_library_round_trip() {
        let key = key().expect("library public key");
        let mut expected = None;
        for source in [Source::GitHub, Source::R2] {
            let index = source.index(true).unwrap().expect("published index");
            let Signed { manifest, proof } = Signed::parse(&index, &key).unwrap();
            let bytes = download_from(source, &manifest, &TransferGuard::unrestricted()).unwrap();
            let status = manifest.verify(&bytes).unwrap();
            assert_eq!(expected.get_or_insert_with(|| manifest.clone()), &manifest);
            manifest.ensure_current(None, status.version - 1).unwrap();
            if let Some(next) = status.version.checked_add(1) {
                assert!(manifest.ensure_current(None, next).is_err());
            }
            let dir = std::env::temp_dir().join(format!(
                "batteryhub-feed-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&dir).unwrap();
            Cache::default()
                .store(&dir, &manifest, &proof, &bytes)
                .unwrap();
            let reopened = Cache::read(&dir, &key).unwrap();
            assert_eq!(reopened.floor.as_ref(), Some(&manifest));
            let read = reopened.document(&dir).unwrap();
            assert_eq!(read, bytes);
            assert_eq!(
                fs::read_dir(manifest.folder(&dir).join("rules"))
                    .unwrap()
                    .count(),
                status.count
            );
            println!(
                "{source:?}: signed library {} / {} rules, offline reload OK",
                status.version, status.count
            );
            fs::remove_dir_all(&dir).unwrap();
        }
        let signed = signed_index(key, &TransferGuard::unrestricted())
            .unwrap()
            .unwrap();
        assert_eq!(signed.manifest, expected.unwrap());
        let base = document(bundled()).unwrap();
        assert_eq!(
            already_bundled(&signed.manifest, None, base.version, base.version).unwrap(),
            signed.manifest.version <= base.version
        );
    }

    #[test]
    fn newer_bundle_ignores_a_lagging_feed_but_not_conflicts_or_rollbacks() {
        let v = document(bundled()).unwrap().version;
        let (key, proof) = fixture(v, bundled());
        let current = unpack(&proof, &key).unwrap().0;
        assert!(already_bundled(&current, None, v, v).unwrap());
        let mut before = current.clone();
        before.version -= 1;
        assert!(already_bundled(&before, None, v, v).unwrap());
        assert!(already_bundled(&before, Some(&before), v, v).unwrap());
        assert!(already_bundled(&before, Some(&current), v, v).is_err());
        assert!(already_bundled(&before, None, v + 1, v).is_err());
        let mut conflict = current.clone();
        conflict.length += 1;
        assert!(already_bundled(&conflict, None, v, v).is_err());
        let mut wrong_count = current.clone();
        wrong_count.count += 1;
        assert!(already_bundled(&wrong_count, None, v, v).is_err());
        let mut wrong_digest = current.clone();
        wrong_digest.sha256 = "0".repeat(64);
        assert!(already_bundled(&wrong_digest, None, v, v).is_err());
        conflict.version += 1;
        assert!(!already_bundled(&conflict, None, v, v).unwrap());
    }

    fn fixture(v: u32, bytes: &[u8]) -> (VerifyingKey, Vec<u8>) {
        // This deterministic test signing identity is never a production key.
        let signer = SigningKey::from_bytes(&[0x19; 32]);
        let raw = serde_json::to_vec(&serde_json::json!({
            "schema":1,"version":v,"length":bytes.len(),"count":serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["rules"].as_array().unwrap().len(),
            "sha256":format!("{:x}",Sha256::digest(bytes))
        }))
        .unwrap();
        let signature = signer.sign(&raw).to_bytes();
        (signer.verifying_key(), header(&raw, &signature))
    }
    fn fixture_document(version: u32) -> Vec<u8> {
        let data = std::str::from_utf8(bundled()).unwrap();
        let v = serde_json::from_str::<Version>(data).unwrap().version;
        data.replacen(
            &format!("\"version\": {v}"),
            &format!("\"version\": {version}"),
            1,
        )
        .into_bytes()
    }
    static TEST_DOC: std::sync::LazyLock<Vec<u8>> =
        std::sync::LazyLock::new(|| fixture_document(7));

    #[test]
    fn mirror_library_uses_original_proof_and_retries_invalid_data() {
        let (key, packet) = fixture(7, TEST_DOC.as_slice());
        let signature = packet[4..68]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let mut doc = serde_json::json!({"schema":1,"signature":signature,"manifest":std::str::from_utf8(&packet[68..]).unwrap()});
        let index = Signed::parse(doc.to_string().as_bytes(), &key).unwrap();
        assert_eq!(index.proof, packet);
        let (data, status) = download_document(&index.manifest, |source| {
            Ok(if source == Source::R2 {
                vec![0; TEST_DOC.as_slice().len()]
            } else {
                TEST_DOC.as_slice().to_vec()
            })
        })
        .unwrap();
        assert_eq!(data, TEST_DOC.as_slice());
        assert_eq!(status.version, 7);
        assert!(download_document(&index.manifest, |_| Ok(vec![])).is_err());
        doc["manifest"] = serde_json::json!("{}");
        assert!(Signed::parse(doc.to_string().as_bytes(), &key).is_err());
    }

    #[test]
    fn authenticate_both_the_header_and_payload() {
        let (key, mut proof) = fixture(7, TEST_DOC.as_slice());
        let (m, _) = unpack(&proof, &key).unwrap();
        assert_eq!(m.verify(TEST_DOC.as_slice()).unwrap().version, 7);
        assert!(m.verify(&TEST_DOC.as_slice()[1..]).is_err());
        let mut corrupt = TEST_DOC.as_slice().to_vec();
        corrupt[3] ^= 1;
        assert!(m.verify(&corrupt).is_err());
        for end in [0, 1, 4, 5, HEADER - 1, proof.len() - 1] {
            assert!(unpack(&proof[..end], &key).is_none());
        }
        proof[5] ^= 1;
        assert!(unpack(&proof, &key).is_none());
        proof[5] ^= 1;
        proof[HEADER + 1] ^= 1;
        assert!(unpack(&proof, &key).is_none());
    }

    #[test]
    fn good_signature_is_not_enough_for_bad_rules_or_mismatched_versions() {
        let bad = br#"{"schema":1,"version":7,"rules":[{"run":"untrusted.exe"}]}"#;
        let (key, proof) = fixture(7, bad);
        assert!(unpack(&proof, &key).unwrap().0.verify(bad).is_err());
        let (_, proof) = fixture(8, TEST_DOC.as_slice());
        assert!(
            unpack(&proof, &key)
                .unwrap()
                .0
                .verify(TEST_DOC.as_slice())
                .is_err()
        );
        let (_, proof) = fixture(0, TEST_DOC.as_slice());
        assert!(unpack(&proof, &key).is_none());
    }

    #[test]
    fn reject_rollback_and_reuse_of_a_version_number() {
        let (key, proof) = fixture(7, TEST_DOC.as_slice());
        let (mut m, _) = unpack(&proof, &key).unwrap();
        let floor = m.clone();
        assert!(m.ensure_current(Some(&floor), 7).is_ok());
        assert!(m.ensure_current(None, 8).is_err());
        m.length += 1;
        assert!(m.ensure_current(Some(&floor), 7).is_err());
        m.version = 6;
        assert!(m.ensure_current(Some(&floor), 1).is_err());
        m.version = 8;
        assert!(m.ensure_current(Some(&floor), 7).is_ok());
    }

    #[test]
    fn mixed_generation_is_verified_before_projection_and_resolved_again_offline() {
        use serde_json::{Value, json};
        let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
        let v = doc["version"].as_u64().unwrap() as u32 + 1;
        doc["version"] = json!(v);
        let mut rows = doc
            .as_object_mut()
            .unwrap()
            .remove("rules")
            .unwrap()
            .as_array()
            .unwrap()
            .clone();
        let mut new = rows
            .iter()
            .find(|r| r["id"] == "1038:230A")
            .unwrap()
            .clone();
        new["id"] = json!("F92C:1234");
        new["compat"] = json!({"revision":1,"requires":{"hid.input":1}});
        rows.push(new.clone());
        new["id"] = json!("F92C:5678");
        new["compat"] = json!({"revision":1,"requires":{"future.transport":1}});
        new["config"]["futureTransport"] = json!(true);
        rows.push(new);
        rows.sort_by_cached_key(|r| {
            crate::library_files::rule_filename(r["product"].as_str().or(r["id"].as_str()).unwrap())
                .unwrap()
        });
        let mut head = doc.to_string();
        head.pop();
        let bytes = format!(
            "{head},\"rules\":{}}}\n",
            serde_json::to_string(&rows).unwrap()
        )
        .into_bytes();
        let (key, proof) = fixture(v, &bytes);
        let (m, _) = unpack(&proof, &key).unwrap();
        let projected = m.verify(&bytes).unwrap();
        assert_eq!(projected.count + 1, m.count);
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-projection-{}",
            getrandom::u64().unwrap()
        ));
        Cache::default().store(&dir, &m, &proof, &bytes).unwrap();
        let cache = Cache::read(&dir, &key).unwrap();
        let read = cache.document(&dir).unwrap();
        assert_eq!(read, bytes);
        assert_eq!(m.verify(&read).unwrap().count, projected.count);
        let mut damaged = read;
        damaged[10] ^= 1;
        assert!(m.verify(&damaged).is_err());
        assert!(m.ensure_current(None, v + 1).is_err());
        let skipped = m.folder(&dir).join("rules/F92C-5678.json");
        std::fs::write(skipped, b"{}").unwrap();
        assert!(cache.document(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn large_signed_catalog_round_trips_without_a_rule_count_ceiling() {
        let mut doc: serde_json::Value = serde_json::from_slice(&TEST_DOC).unwrap();
        let mut rows = doc["rules"].take().as_array().unwrap().clone();
        let template = rows
            .iter()
            .find(|r| r["id"] == "1038:230A")
            .unwrap()
            .clone();
        for n in 1..=64 {
            let mut rule = template.clone();
            rule["id"] = serde_json::json!(format!("F978:{n:04X}"));
            rule["config"]["flows"][0]["key"] = serde_json::json!(format!("fixture:{n:04X}"));
            rows.push(rule);
        }
        assert!(rows.len() > 2048);
        rows.sort_by_cached_key(|r| {
            r["product"]
                .as_str()
                .or(r["id"].as_str())
                .unwrap()
                .replace(':', "-")
                .replace('*', "any")
                + ".json"
        });
        // Only the header precedes the canonical rules array.
        let mut header = doc.as_object().unwrap().clone();
        header.remove("rules");
        let mut text = serde_json::to_string(&header).unwrap();
        text.pop();
        let bytes = format!(
            "{text},\"rules\":{}}}\n",
            serde_json::to_string(&rows).unwrap()
        )
        .into_bytes();
        let (key, proof) = fixture(7, &bytes);
        let (mut m, _) = unpack(&proof, &key).unwrap();
        assert_eq!(m.verify(&bytes).unwrap().count, rows.len());
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-large-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        Cache::default().store(&dir, &m, &proof, &bytes).unwrap();
        assert_eq!(
            Cache::read(&dir, &key).unwrap().document(&dir).unwrap(),
            bytes
        );
        fs::remove_dir_all(dir).unwrap();
        m.count -= 1;
        assert!(m.verify(&bytes).is_err());
    }

    fn small_cache(version: u32) -> (VerifyingKey, Manifest, Vec<u8>, Vec<u8>) {
        let bytes = format!("{{\"version\":{version},\"rules\":[{{\"id\":\"1234:5678\"}}]}}\n")
            .into_bytes();
        let (key, proof) = fixture(version, &bytes);
        let m = unpack(&proof, &key).unwrap().0;
        (key, m, proof, bytes)
    }

    #[test]
    fn busy_proof_does_not_make_an_installed_library_look_like_a_failed_update() {
        use std::os::windows::fs::OpenOptionsExt;
        for (file, committed) in [("library.version", false), ("library.proof", true)] {
            let dir = std::env::temp_dir()
                .join(format!("batteryhub-publish-{}", getrandom::u64().unwrap()));
            let (key, m, proof, bytes) = small_cache(7);
            Cache::default().store(&dir, &m, &proof, &bytes).unwrap();
            let cache = Cache::read(&dir, &key).unwrap();
            let (_, next, proof, bytes) = small_cache(8);
            let hold = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(dir.join(file))
                .unwrap();
            let result = cache.store(&dir, &next, &proof, &bytes);
            drop(hold);
            let saved = Cache::read(&dir, &key).unwrap();
            let version = saved.floor.as_ref().unwrap().version;
            let previous_proof = fs::read(dir.join("library.proof")).unwrap();
            assert!(saved.read_document(&dir, false).is_some());
            assert_eq!(previous_proof, fs::read(dir.join("library.proof")).unwrap());
            let usable = saved.document(&dir).is_some();
            assert_eq!(
                fs::read(dir.join("library.proof")).unwrap(),
                fs::read(dir.join("library.version")).unwrap()
            );
            assert_eq!(next.folder(&dir).exists(), committed);
            fs::remove_dir_all(&dir).unwrap();
            assert!(usable);
            assert_eq!(version, if committed { 8 } else { 7 });
            assert_eq!(
                result.is_ok(),
                committed,
                "{file} left version {version}: {result:?}"
            );
        }
    }

    #[test]
    fn cancelled_publication_preserves_live_and_recovery_libraries() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir =
            std::env::temp_dir().join(format!("batteryhub-cancel-{}", getrandom::u64().unwrap()));
        let (key, m, proof, bytes) = small_cache(6);
        Cache::default().store(&dir, &m, &proof, &bytes).unwrap();
        let (_, current, data, base) = small_cache(7);
        Cache::read(&dir, &key)
            .unwrap()
            .store(&dir, &current, &data, &base)
            .unwrap();
        let (_, next, proof8, bytes8) = small_cache(8);
        let cache = Cache::read(&dir, &key).unwrap();
        // The first rename is blocked. Before the retry starts a personal
        // edit conflicts with the new generation, or a game pauses updates.
        let mut handle = Some(
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(dir.join("library.version"))
                .unwrap(),
        );
        let mut attempts = 0;
        let outcome = cache.store_with(&dir, &next, &proof8, &bytes8, |commit| {
            attempts += 1;
            if attempts == 1 {
                let result = commit();
                drop(handle.take());
                result
            } else {
                Err("cancel".into())
            }
        });
        let after = Cache::read(&dir, &key).unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(outcome.unwrap_err(), "cancel");
        assert_eq!(after.document(&dir), Some(base));
        assert_eq!(cache::previous(&dir, &key).unwrap().version, 6);
        assert!(!next.folder(&dir).exists());
        assert!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .all(|item| !item.file_name().to_string_lossy().ends_with(".tmp"))
        );
        cache.store(&dir, &next, &proof8, &bytes8).unwrap();
        assert_eq!(cache::previous(&dir, &key).unwrap().version, 7);
        assert_eq!(
            Cache::read(&dir, &key).unwrap().document(&dir),
            Some(bytes8)
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stale_download_cannot_overwrite_a_newer_generation_or_its_mirror() {
        let dir =
            std::env::temp_dir().join(format!("batteryhub-stale-{}", getrandom::u64().unwrap()));
        let (key, m, proof, bytes) = small_cache(7);
        Cache::default().store(&dir, &m, &proof, &bytes).unwrap();
        replace(&dir.join("library.proof"), b"broken").unwrap();
        let old = Cache::read(&dir, &key).unwrap();
        let (_, next, proof8, bytes8) = small_cache(8);
        let (_, newer, proof9, bytes9) = small_cache(9);
        old.store(&dir, &newer, &proof9, &bytes9).unwrap();
        let result = old.store(&dir, &next, &proof8, &bytes8);
        // A reader that had already selected 7 before the other client
        // updated to 9 can still use 7, but must not "repair" the new proof.
        assert_eq!(old.document(&dir), Some(bytes));
        assert!(result.is_err());
        assert!(!next.folder(&dir).exists());
        for name in ["library.version", "library.proof"] {
            assert_eq!(fs::read(dir.join(name)).unwrap(), proof9);
        }
        assert_eq!(
            Cache::read(&dir, &key).unwrap().document(&dir),
            Some(bytes9)
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn single_transfer_installs_only_independent_files_and_survives_restart() {
        let (key, proof) = fixture(7, TEST_DOC.as_slice());
        let m = unpack(&proof, &key).unwrap().0;
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-library-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut calls = 0;
        let (data, _) = download_document(&m, |_| {
            calls += 1;
            Ok(TEST_DOC.clone())
        })
        .unwrap();
        assert_eq!(calls, 1);
        Cache::default().store(&dir, &m, &proof, &data).unwrap();
        let root = m.folder(&dir);
        assert_eq!(fs::read_dir(root.join("rules")).unwrap().count(), m.count);
        for name in ["library.bin", "library.mirror", "library.json"] {
            assert!(!dir.join(name).exists() && !root.join(name).exists());
        }
        assert_eq!(crate::library_files::source(&root).unwrap(), data);
        replace(&dir.join("library.proof"), b"corrupt").unwrap();
        let c = Cache::read(&dir, &key).unwrap();
        assert_eq!(c.document(&dir).unwrap(), data);
        // A noncanonical payload must not advance the version pointer.
        let mut newer = fixture_document(8);
        newer.push(b' ');
        let (_, proof8) = fixture(8, &newer);
        let m8 = unpack(&proof8, &key).unwrap().0;
        assert!(c.store(&dir, &m8, &proof8, &newer).is_err());
        assert_eq!(
            Cache::read(&dir, &key).unwrap().document(&dir).unwrap(),
            data
        );
        let path = fs::read_dir(root.join("rules"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        replace(&path, b"{}").unwrap();
        assert!(c.document(&dir).is_none());
        assert_eq!(c.floor.as_ref().unwrap().version, 7);
        c.store(&dir, &m, &proof, &data).unwrap();
        assert_eq!(c.document(&dir).unwrap(), data);

        let newer = fixture_document(8);
        let (_, proof8) = fixture(8, &newer);
        let m8 = unpack(&proof8, &key).unwrap().0;
        c.store(&dir, &m8, &proof8, &newer).unwrap();
        assert!(root.exists());
        // A second client can read a complete signed generation but be
        // unable to bind an existing personal rule to it. Recover the last
        // compatible one without changing the version floor or the error.
        let fresh = Cache::read(&dir, &key).unwrap();
        let mut attempts = vec![];
        let result = restore(&fresh, &dir, &key, &m8, false, 6, |data| {
            attempts.push(data.version);
            if data.version == 8 {
                Err("binding conflict".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), "binding conflict");
        assert_eq!(attempts, [8, 7]);
        assert_eq!(Cache::read(&dir, &key).unwrap().floor, Some(m8.clone()));
        let recovered = cache::previous_data(&dir, &key, 6, 8).unwrap();
        assert_eq!(recovered.version, 7);
        assert_eq!(recovered.count, m.count);
        assert_eq!(recovered.snapshot.count(), m.count);
        assert_eq!(crate::library_files::source(&m.folder(&dir)).unwrap(), data);
        assert!(cache::previous_data(&dir, &key, 7, 8).is_none());
        assert!(cache::previous_data(&dir, &key, 6, 7).is_none());
        replace(&path, b"{}").unwrap();
        assert!(cache::previous_data(&dir, &key, 6, 8).is_none());
        assert_eq!(
            Cache::read(&dir, &key).unwrap().document(&dir).unwrap(),
            newer
        );
        replace(&dir.join("library.proof"), b"corrupt").unwrap();
        replace(&dir.join("library.version"), b"corrupt").unwrap();
        assert!(Cache::read(&dir, &key).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn direct_legacy_upgrade_preserves_a_verified_recovery_generation() {
        let (key, proof) = fixture(7, &TEST_DOC);
        let dir =
            std::env::temp_dir().join(format!("batteryhub-upgrade-{}", getrandom::u64().unwrap()));
        replace(
            &dir.join("library.bin"),
            &[proof.as_slice(), TEST_DOC.as_slice()].concat(),
        )
        .unwrap();
        let old = Cache::read(&dir, &key).unwrap();
        let next = fixture_document(8);
        let (_, proof8) = fixture(8, &next);
        let m = unpack(&proof8, &key).unwrap().0;
        old.store(&dir, &m, &proof8, &next).unwrap();
        let loaded = Cache::read(&dir, &key).unwrap();
        let current = loaded.floor.as_ref().unwrap().version;
        replace(&m.folder(&dir).join("metadata.json"), b"{}").unwrap();
        assert!(loaded.read_document(&dir, false).is_none());
        let previous = cache::previous_data(&dir, &key, 6, current).map(|v| v.version);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(current, 8);
        assert_eq!(previous, Some(7));
    }
    #[test]
    fn verified_legacy_cache_is_split_offline() {
        let (key, proof) = fixture(7, &TEST_DOC);
        let dir =
            std::env::temp_dir().join(format!("batteryhub-migrate-{}", getrandom::u64().unwrap()));
        replace(
            &dir.join("library.mirror"),
            &[proof.as_slice(), TEST_DOC.as_slice()].concat(),
        )
        .unwrap();
        let c = Cache::read(&dir, &key).unwrap();
        assert_eq!(
            c.read_document(&dir, false).as_deref(),
            Some(TEST_DOC.as_slice())
        );
        assert!(dir.join("library.mirror").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(c.document(&dir).as_deref(), Some(TEST_DOC.as_slice()));
        assert!(!dir.join("library.mirror").exists());
        assert_eq!(
            Cache::read(&dir, &key).unwrap().document(&dir).as_deref(),
            Some(TEST_DOC.as_slice())
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
