//! Independent, signed updates for the Windows distribution and device rules.
//! The signed checksum binds both version and architecture via the exact
//! installer filename. A public key is only accepted at build time.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Networking::WinHttp::*, Storage::FileSystem::FILE_SHARE_READ, UI::Shell::ShellExecuteW,
};

const REPO: &str = "BigTiger12688/BatteryHub";
// The list remains useful if only previews exist or the repo has no releases.
const DOWNLOADS: &str = "https://github.com/BigTiger12688/BatteryHub/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PUBLIC_KEY: Option<&str> = option_env!("BATTERYHUB_UPDATE_PUBLIC_KEY");
const MAX_SETUP: usize = 128 * 1024 * 1024;

pub mod library;
mod sources;
use sources::Source;

/// Cooperatively yield a background transfer to the foreground. Once the
/// caller cancels, a mirror retry must not restart that same transfer.
pub struct TransferGuard<'a> {
    pause: &'a dyn Fn() -> bool,
    deferred: std::cell::Cell<bool>,
}

impl<'a> TransferGuard<'a> {
    fn unrestricted() -> Self {
        Self::new(&|| false)
    }

    pub fn new(pause: &'a dyn Fn() -> bool) -> Self {
        Self {
            pause,
            deferred: std::cell::Cell::new(false),
        }
    }

    pub fn deferred(&self) -> bool {
        self.deferred.get()
    }

    pub fn checkpoint(&self) -> Result<(), String> {
        if self.deferred() || (self.pause)() {
            self.deferred.set(true);
            return Err("后台更新已暂缓。".into());
        }
        Ok(())
    }

    fn get(
        &self,
        host: &str,
        path: &str,
        max: usize,
        redirect: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let mut bytes = Vec::new();
        transfer(host, path, max, redirect, &mut bytes, self).map(|found| found.then_some(bytes))
    }
}

#[derive(Debug, Clone)]
pub enum SoftwareCheck {
    NoRelease,
    Current,
    Available(Release),
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    tag: String,
    proof: Option<Proof>,
}
#[derive(Debug, Clone)]
struct Proof {
    checksum: Vec<u8>,
    signature: Signature,
    size: usize,
}
#[derive(Deserialize)]
struct Latest {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Channel {
    Beta(u32),
    Rc(u32),
    Stable,
}

fn number(part: &str) -> Option<u32> {
    if part.is_empty()
        || part.len() > 9
        || !part.bytes().all(|b| b.is_ascii_digit())
        || (part.len() > 1 && part.starts_with('0'))
    {
        return None;
    }
    part.parse().ok()
}

fn version(s: &str) -> Option<([u32; 3], Channel)> {
    let (base, channel) = match s.split_once('-') {
        None => (s, Channel::Stable),
        Some((base, suffix)) => {
            let (kind, serial) = suffix.split_once('.')?;
            let serial = number(serial)?;
            let channel = match kind {
                "beta" => Channel::Beta(serial),
                "rc" => Channel::Rc(serial),
                _ => return None,
            };
            (base, channel)
        }
    };
    let mut parts = base.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        *n = number(parts.next()?)?;
    }
    parts.next().is_none().then_some((result, channel))
}

fn newer(tag: &str, current: &str) -> Option<String> {
    let s = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let candidate = version(s)?;
    if candidate.1 != Channel::Stable && !tag.starts_with(['v', 'V']) {
        return None;
    }
    (candidate > version(current)?).then(|| s.to_string())
}
fn installer(v: &str) -> Option<String> {
    version(v)?;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!("BatteryHub-{v}-windows-{arch}-Setup.exe"))
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut result = [0; N];
    for (i, n) in result.iter_mut().enumerate() {
        *n = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(result)
}

fn parse_key(hex: &str) -> Option<VerifyingKey> {
    let bytes = unhex::<32>(hex.trim())?;
    VerifyingKey::from_bytes(&bytes)
        .ok()
        .filter(|k| !k.is_weak())
}
fn key() -> Option<VerifyingKey> {
    parse_key(PUBLIC_KEY?)
}

impl Proof {
    fn digest(&self, key: &VerifyingKey, name: &str) -> Option<[u8; 32]> {
        key.verify_strict(&self.checksum, &self.signature).ok()?;
        let line = std::str::from_utf8(&self.checksum).ok()?;
        let line = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        let (hex, file) = line.split_once("  ")?;
        if file != name || !(1..=MAX_SETUP).contains(&self.size) {
            return None;
        }
        unhex(hex)
    }
}

impl Release {
    fn verified(&self) -> Option<(String, [u8; 32], usize)> {
        if newer(&self.tag, CURRENT)?.as_str() != self.version {
            return None;
        }
        let name = installer(&self.version)?;
        let proof = self.proof.as_ref()?;
        let hash = proof.digest(&key()?, &name)?;
        Some((name, hash, proof.size))
    }

    pub fn trusted(&self) -> bool {
        self.verified().is_some()
    }

    pub fn downloaded(&self) -> bool {
        self.verified()
            .is_some_and(|(_, hash, size)| cached_setup(&setup_path(), size, &hash).is_some())
    }

    /// Cache one installer, never execute it. A later installation always
    /// checks against the currently selected release's signed digest again.
    pub fn predownload(&self) -> Result<(), String> {
        self.predownload_with(&TransferGuard::unrestricted())
    }

    pub fn predownload_with(&self, guard: &TransferGuard<'_>) -> Result<(), String> {
        guard.checkpoint()?;
        let (name, hash, size) = self.verified().ok_or("未验证更新签名，无法预下载。")?;
        let path = setup_path();
        if cached_setup(&path, size, &hash).is_some() {
            return Ok(());
        }
        let bytes = setup_download(&self.tag, &name, size, &hash, guard)?;
        guard.checkpoint()?;
        replace(&path, &bytes)
    }

    /// Call only after explicit user confirmation. No silent-install arguments,
    /// shell command strings, or executable paths supplied by release metadata.
    pub fn install(&self) -> Result<(), String> {
        let (name, expected, size) = self
            .verified()
            .ok_or("此版本没有可验证的更新签名，请前往 GitHub 发布页。")?;
        let bytes = match cached_setup(&setup_path(), size, &expected) {
            Some(bytes) => bytes,
            None => setup_download(
                &self.tag,
                &name,
                size,
                &expected,
                &TransferGuard::unrestricted(),
            )?,
        };
        if !valid_setup(&bytes, size, &expected) {
            return Err("安装包长度或 SHA-256 校验失败。".into());
        }
        let dir = crate::monitor::data_dir().join("updates");
        fs::create_dir_all(&dir).map_err(io_error)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "系统时间异常")?
            .as_nanos();
        let staging = dir.join(format!("{}-{now}", std::process::id()));
        fs::create_dir(&staging).map_err(io_error)?;
        let path = staging.join(&name);
        let write = || -> io::Result<()> {
            let mut f = OpenOptions::new()
                .create_new(true)
                .write(true)
                .share_mode(0)
                .open(&path)?;
            f.write_all(&bytes)?;
            f.sync_all()
        };
        write().map_err(io_error)?;
        drop(bytes);
        // Recheck the actual on-disk file with writes/deletion denied, and
        // keep that handle open through CreateProcess.
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .map_err(io_error)?;
        let mut local = Vec::with_capacity(size);
        (&lock)
            .take((size + 1) as u64)
            .read_to_end(&mut local)
            .map_err(io_error)?;
        if !valid_setup(&local, size, &expected) {
            return Err("写入后的安装包未通过复核。".into());
        }
        let child = Command::new(&path)
            .current_dir(&staging)
            .spawn()
            .map_err(io_error)?;
        drop(lock);
        // The installer may close BatteryHub. If this process survives, reap
        // the child and remove this specific staged installer on exit.
        let _ = std::thread::Builder::new()
            .name("setup-cleanup".into())
            .spawn(move || {
                let mut child = child;
                if child.wait().is_ok() {
                    let _ = fs::remove_file(path);
                    let _ = fs::remove_dir(staging);
                }
            });
        Ok(())
    }
}

fn setup_path() -> PathBuf {
    crate::monitor::data_dir().join("updates/setup.cache")
}

fn cached_setup(path: &Path, size: usize, expected: &[u8; 32]) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != size as u64 || !(1..=MAX_SETUP).contains(&size) {
        return None;
    }
    let mut bytes = Vec::with_capacity(size);
    file.take((size + 1) as u64).read_to_end(&mut bytes).ok()?;
    valid_setup(&bytes, size, expected).then_some(bytes)
}

/// Stage beside the destination so a partial write cannot replace good data.
// A scanner can briefly open a freshly written file without FILE_SHARE_DELETE.
// Retry only the atomic rename, never download or re-run an installation here.
fn rename_delays() -> impl Iterator<Item = Duration> {
    [15, 30, 60, 120, 240, 400]
        .into_iter()
        .map(Duration::from_millis)
}
fn busy(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}
fn rename_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut delays = rename_delays();
    loop {
        match fs::rename(from, to) {
            Err(e) if busy(&e) => {
                let Some(delay) = delays.next() else {
                    return Err(e);
                };
                std::thread::sleep(delay);
            }
            other => return other,
        }
    }
}
fn stage_replacement(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = path.parent().ok_or("无效的更新目录。")?;
    fs::create_dir_all(dir).map_err(io_error)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间异常")?
        .as_nanos();
    let temp = dir.join(format!("{}-{now}.tmp", std::process::id()));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&temp)
        .map_err(io_error)?;
    let written = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(io_error(e));
    }
    Ok(temp)
}
fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = stage_replacement(path, bytes)?;
    if let Err(e) = rename_retry(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(io_error(e));
    }
    Ok(())
}

fn valid_setup(data: &[u8], size: usize, expected: &[u8; 32]) -> bool {
    data.len() == size
        && data.starts_with(b"MZ")
        && <[u8; 32]>::from(Sha256::digest(data)) == *expected
}
fn io_error(e: io::Error) -> String {
    format!("更新失败，{e}")
}

fn proof(tag: &str, name: &str, assets: &[Asset], guard: &TransferGuard<'_>) -> Option<Proof> {
    key()?;
    let hash_name = format!("{name}.sha256");
    let sig_name = format!("{hash_name}.sig");
    let size = |name: &str, max: usize| {
        let mut matches = assets.iter().filter(|a| a.name == name);
        let size = matches.next()?.size;
        (matches.next().is_none() && (1..=max).contains(&size)).then_some(size)
    };
    let size_setup = size(name, MAX_SETUP)?;
    let hash_len = size(&hash_name, 512)?;
    if size(&sig_name, 64)? != 64 {
        return None;
    }
    let checksum = asset(tag, &hash_name, hash_len, guard).ok()?;
    let signature = Signature::from_slice(&asset(tag, &sig_name, 64, guard).ok()?).ok()?;
    let proof = Proof {
        checksum,
        signature,
        size: size_setup,
    };
    proof.digest(&key()?, name)?;
    Some(proof)
}

/// Fetch metadata and, in official builds only, small signature assets. This
/// path never downloads an installer and does not launch any process.
pub fn check() -> Result<Option<Release>, String> {
    Ok(match check_detailed()? {
        SoftwareCheck::Available(r) => Some(r),
        SoftwareCheck::NoRelease | SoftwareCheck::Current => None,
    })
}

pub fn check_detailed() -> Result<SoftwareCheck, String> {
    check_channel(false)
}

fn selected(releases: Vec<Latest>, preview: bool) -> Option<Latest> {
    releases
        .into_iter()
        .filter(|r| {
            if r.draft || (r.prerelease && !preview) {
                return false;
            }
            let raw = r.tag_name.strip_prefix(['v', 'V']).unwrap_or(&r.tag_name);
            version(raw).is_some_and(|(_, channel)| match channel {
                Channel::Stable => !r.prerelease,
                _ => r.prerelease && r.tag_name.starts_with(['v', 'V']),
            })
        })
        .max_by_key(|r| version(r.tag_name.strip_prefix(['v', 'V']).unwrap_or(&r.tag_name)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u8,
    releases: Vec<IndexEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IndexEntry {
    tag: String,
    size: usize,
    checksum: String,
    signature: String,
}

// The index transports the exact signed bytes from the release. Never use
// arbitrary download URLs or trust an unsigned tag to select a package.
fn from_index(bytes: &[u8], preview: bool, public: &VerifyingKey) -> Option<Release> {
    let index: Index = serde_json::from_slice(bytes).ok()?;
    if index.schema != 1 || !(1..=2).contains(&index.releases.len()) {
        return None;
    }
    index
        .releases
        .into_iter()
        .filter_map(|entry| {
            let raw = entry.tag.strip_prefix(['v', 'V'])?;
            let rank = version(raw)?;
            if !preview && rank.1 != Channel::Stable {
                return None;
            }
            let proof = Proof {
                checksum: entry.checksum.into_bytes(),
                signature: Signature::from_bytes(&unhex(&entry.signature)?),
                size: entry.size,
            };
            proof.digest(public, &installer(raw)?)?;
            Some((
                rank,
                Release {
                    version: raw.to_owned(),
                    tag: entry.tag,
                    proof: Some(proof),
                },
            ))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| r)
}

fn newest(a: Release, b: Release) -> Result<Release, String> {
    if a.version == b.version
        && a.proof.as_ref().map(|p| (&p.checksum, p.size))
            != b.proof.as_ref().map(|p| (&p.checksum, p.size))
    {
        return Err("同一版本的更新文件不一致。".into());
    }
    Ok(if version(&a.version) >= version(&b.version) {
        a
    } else {
        b
    })
}

pub fn check_channel(preview: bool) -> Result<SoftwareCheck, String> {
    check_channel_with(preview, &TransferGuard::unrestricted())
}

pub fn check_channel_with(
    preview: bool,
    guard: &TransferGuard<'_>,
) -> Result<SoftwareCheck, String> {
    guard.checkpoint()?;
    if let Some(public) = key() {
        let static_result = sources::race(
            move |source| {
                let Some(bytes) = source.index(false)? else {
                    return Ok(None);
                };
                from_index(&bytes, preview, &public)
                    .map(Some)
                    .ok_or_else(|| "更新签名无效。".into())
            },
            newest,
        );
        // The two small index requests may have started before a game.
        // Don't start the larger legacy API fallback after a transition.
        guard.checkpoint()?;
        if let Some(r) = static_result? {
            return Ok(if newer(&r.tag, CURRENT).is_some() {
                SoftwareCheck::Available(r)
            } else {
                SoftwareCheck::Current
            });
        }
    }
    // Bootstrap and compatibility for repositories without a static feed.
    let path = if preview {
        "releases?per_page=30"
    } else {
        "releases/latest"
    };
    let api_path = format!("/repos/{REPO}/{path}");
    let body = guard.get("api.github.com", &api_path, 4 * 1024 * 1024, false)?;
    interpret(body.as_deref(), preview, guard)
}

fn interpret(
    body: Option<&[u8]>,
    preview: bool,
    guard: &TransferGuard<'_>,
) -> Result<SoftwareCheck, String> {
    let Some(body) = body else {
        return Ok(SoftwareCheck::NoRelease);
    };
    let releases = if preview {
        serde_json::from_slice(body)
    } else {
        serde_json::from_slice(body).map(|r| vec![r])
    }
    .map_err(|_| "无法解析 GitHub 发布信息。")?;
    let Some(latest) = selected(releases, preview) else {
        return Ok(SoftwareCheck::NoRelease);
    };
    let Some(version) = newer(&latest.tag_name, CURRENT) else {
        return Ok(SoftwareCheck::Current);
    };
    let proof =
        installer(&version).and_then(|name| proof(&latest.tag_name, &name, &latest.assets, guard));
    guard.checkpoint()?;
    Ok(SoftwareCheck::Available(Release {
        version,
        tag: latest.tag_name,
        proof,
    }))
}

pub fn open_downloads() {
    let url = wide(DOWNLOADS);
    // SAFETY: fixed HTTPS URL, NUL-terminated, no parameters or custom verbs.
    unsafe {
        ShellExecuteW(null_mut(), null(), url.as_ptr(), null(), null(), 1);
    }
}

fn asset(tag: &str, name: &str, max: usize, guard: &TransferGuard<'_>) -> Result<Vec<u8>, String> {
    let path = format!("/{REPO}/releases/download/{tag}/{name}");
    guard
        .get("github.com", &path, max, true)?
        .ok_or_else(|| "GitHub 上缺少安装包或校验文件。".into())
}

fn setup_download(
    tag: &str,
    name: &str,
    size: usize,
    hash: &[u8; 32],
    guard: &TransferGuard<'_>,
) -> Result<Vec<u8>, String> {
    download_verified(size, hash, |source, bytes| {
        let (host, path, redirect) = source.endpoint("software", tag, name);
        transfer(host, &path, size, redirect, bytes, guard)
    })
}

// An interrupted transfer can continue from the other mirror. A corrupt
// response is discarded, never resumed or written into the verified cache.
fn download_verified(
    size: usize,
    hash: &[u8; 32],
    mut fetch: impl FnMut(Source, &mut Vec<u8>) -> Result<bool, String>,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut error = "安装包长度或 SHA-256 校验失败。".to_string();
    for source in [Source::R2, Source::GitHub, Source::R2, Source::GitHub] {
        match fetch(source, &mut bytes) {
            Ok(true) if valid_setup(&bytes, size, hash) => return Ok(bytes),
            Ok(false) => continue,
            Err(e) => error = e,
            Ok(true) => error = "安装包长度或 SHA-256 校验失败。".into(),
        }
        if bytes.len() >= size || !bytes.starts_with(b"MZ") {
            bytes.clear();
        }
    }
    Err(error)
}
fn asset_redirect(location: &str) -> Option<(&str, &str)> {
    if !location.is_ascii()
        || location
            .bytes()
            .any(|b| b <= 32 || b == 127 || b == b'\\' || b == b'#')
    {
        return None;
    }
    let s = location.strip_prefix("https://")?;
    let (host, path) = s.split_at(s.find('/')?);
    if !matches!(
        host,
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    ) || !path.starts_with("/github-production-release-asset/")
    {
        return None;
    }
    Some((host, path))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn ok(success: i32) -> Result<(), String> {
    if success != 0 {
        Ok(())
    } else {
        Err(io_error(io::Error::last_os_error()))
    }
}

struct Handle(*mut c_void);
impl Handle {
    fn checked(h: *mut c_void) -> Result<Self, String> {
        if h.is_null() {
            Err(io_error(io::Error::last_os_error()))
        } else {
            Ok(Self(h))
        }
    }
    fn option(&self, option: u32, value: u32) -> Result<(), String> {
        // SAFETY: option is a documented DWORD setting copied synchronously.
        unsafe {
            ok(WinHttpSetOption(
                self.0,
                option,
                (&value as *const u32).cast(),
                4,
            ))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each non-null handle is uniquely owned until this point.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn get(host: &str, path: &str, max: usize, redirect: bool) -> Result<Option<Vec<u8>>, String> {
    TransferGuard::unrestricted().get(host, path, max, redirect)
}

fn transfer(
    host: &str,
    path: &str,
    max: usize,
    redirect: bool,
    bytes: &mut Vec<u8>,
    guard: &TransferGuard<'_>,
) -> Result<bool, String> {
    guard.checkpoint()?;
    let agent = wide(concat!("BatteryHub/", env!("CARGO_PKG_VERSION")));
    let mirror = host == sources::MIRROR;
    let host = wide(host);
    let path = wide(path);
    let end = Instant::now() + Duration::from_secs(if max > 4 * 1024 * 1024 { 120 } else { 20 });
    // SAFETY: synchronous WinHTTP session. Strings are NUL-terminated; all
    // handles, header buffers and response buffers outlive each native call.
    unsafe {
        let session = Handle::checked(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        let connect = if mirror { 3000 } else { 5000 };
        ok(WinHttpSetTimeouts(session.0, connect, connect, 8000, 10000))?;
        let conn = Handle::checked(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let req = Handle::checked(WinHttpOpenRequest(
            conn.0,
            null(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY,
        ))?;
        req.option(
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        )?;
        req.option(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES)?;
        req.option(
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
        )?;
        if bytes.is_empty() {
            ok(WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0))?;
        } else {
            let range = wide(&format!("Range: bytes={}-\r\n", bytes.len()));
            ok(WinHttpSendRequest(
                req.0,
                range.as_ptr(),
                (range.len() - 1) as u32,
                null(),
                0,
                0,
                0,
            ))?;
        }
        ok(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0u32;
        let mut len = 4;
        ok(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        ))?;
        match status {
            200 => bytes.clear(),
            206 if !bytes.is_empty() => {
                let mut buf = [0u16; 128];
                len = std::mem::size_of_val(&buf) as u32;
                ok(WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_CONTENT_RANGE,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut len,
                    null_mut(),
                ))?;
                let range = String::from_utf16_lossy(&buf[..len as usize / 2]);
                if range != format!("bytes {}-{}/{}", bytes.len(), max - 1, max) {
                    bytes.clear();
                    return Err("下载范围无效。".into());
                }
            }
            404 => return Ok(false),
            301 | 302 | 303 | 307 | 308 if redirect => {
                let mut buf = [0u16; 8192];
                len = std::mem::size_of_val(&buf) as u32;
                ok(WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut len,
                    null_mut(),
                ))?;
                let location = String::from_utf16(&buf[..len as usize / 2])
                    .map_err(|_| "下载地址格式错误。")?;
                let (host, path) =
                    asset_redirect(&location).ok_or("拒绝非 GitHub 发布资源的重定向。")?;
                return transfer(host, path, max, false, bytes, guard);
            }
            416 => {
                bytes.clear();
                return Err("下载范围无效。".into());
            }
            _ if mirror => return Err(format!("Cloudflare R2 HTTP {status}")),
            _ => return Err(format!("GitHub 返回 HTTP {status}。")),
        }
        let mut buf = [0u8; 32768];
        loop {
            guard.checkpoint()?;
            if Instant::now() >= end {
                return Err("更新下载超时。".into());
            }
            let mut count = 0;
            ok(WinHttpReadData(
                req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut count,
            ))?;
            if count == 0 {
                break;
            }
            if bytes.len() + count as usize > max {
                return Err("下载内容超过允许的大小。".into());
            }
            bytes.extend_from_slice(&buf[..count as usize]);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn background_transfer_cannot_restart_on_a_mirror_after_deferral() {
        let playing = std::cell::Cell::new(false);
        let pause = || playing.get();
        let guard = TransferGuard::new(&pause);
        assert!(guard.checkpoint().is_ok());
        playing.set(true);
        let mut bytes = b"MZpartial".to_vec();
        assert!(transfer("", "", 32, false, &mut bytes, &guard).is_err());
        playing.set(false);
        assert!(guard.deferred());
        assert!(guard.checkpoint().is_err());
        assert!(check_channel_with(false, &guard).is_err());
        assert!(library::check_with(true, &guard).is_err());
        assert!(guard.get("", "", 32, false).is_err());
        assert_eq!(bytes.as_slice(), b"MZpartial");
        assert!(TransferGuard::new(&pause).checkpoint().is_ok());
    }

    // An opt-in end-to-end check for maintainers. It never writes an
    // installer to disk or invokes setup, even for a newer release.
    #[test]
    #[ignore = "Downloads the public signed installer into memory over WinHTTP"]
    fn live_signed_download() {
        let public = key().unwrap();
        let check = |source: Source| {
            let index = source.index(false).unwrap().expect("missing app index");
            let release = from_index(&index, false, &public).expect("invalid app index");
            let name = installer(&release.version).unwrap();
            let proof = release.proof.unwrap();
            let digest = proof.digest(&public, &name).unwrap();
            let (host, path, redirect) = source.endpoint("software", &release.tag, &name);
            let mut bytes = get(host, &path, proof.size, redirect).unwrap().unwrap();
            assert!(valid_setup(&bytes, proof.size, &digest));
            bytes.truncate(bytes.len() / 2);
            assert!(
                transfer(
                    host,
                    &path,
                    proof.size,
                    redirect,
                    &mut bytes,
                    &TransferGuard::unrestricted()
                )
                .unwrap()
            );
            assert!(valid_setup(&bytes, proof.size, &digest));
            println!("{host}: {} ({} bytes)", release.tag, proof.size);
            (release.tag, digest)
        };
        let github = check(Source::GitHub);
        if std::env::var("BATTERYHUB_TEST_R2").as_deref() == Ok("1") {
            assert_eq!(check(Source::R2), github);
        }
    }

    #[test]
    fn static_index_binds_versions_to_signed_file_names() {
        let signer = SigningKey::from_bytes(&[13; 32]);
        let entry = |v: &str| {
            let raw = format!(
                "{:x}  {}\n",
                Sha256::digest(b"MZtest"),
                installer(v).unwrap()
            );
            let sig = signer
                .sign(raw.as_bytes())
                .to_bytes()
                .map(|b| format!("{b:02x}"))
                .concat();
            serde_json::json!({"tag":format!("v{v}"),"size":6,"checksum":raw,"signature":sig})
        };
        let mut doc =
            serde_json::json!({"schema":1,"releases":[entry("1.2.0"),entry("1.3.0-rc.1")]});
        let read = |doc: &serde_json::Value, preview| {
            from_index(doc.to_string().as_bytes(), preview, &signer.verifying_key())
        };
        assert_eq!(read(&doc, false).unwrap().tag, "v1.2.0");
        doc["releases"][0]["tag"] = serde_json::json!("V1.2.0");
        assert_eq!(read(&doc, false).unwrap().tag, "V1.2.0");
        assert_eq!(newer("V1.2.0", "1.0.0").as_deref(), Some("1.2.0"));
        let name = "installer.exe";
        assert_eq!(
            Source::R2.endpoint("software", "V1.2.0", name).1,
            "/software/releases/v1.2.0/installer.exe"
        );
        assert!(
            Source::GitHub
                .endpoint("software", "V1.2.0", name)
                .1
                .contains("/download/V1.2.0/")
        );
        assert_eq!(read(&doc, true).unwrap().tag, "v1.3.0-rc.1");
        let first = read(&doc, false).unwrap();
        doc["releases"][0]["size"] = serde_json::json!(10);
        assert!(newest(first, read(&doc, false).unwrap()).is_err());
        doc["releases"][0]["tag"] = serde_json::json!("v2.0.0");
        assert!(read(&doc, false).is_none());
        doc["releases"][1]["signature"] = serde_json::json!("00".repeat(64));
        assert!(read(&doc, true).is_none());
    }

    #[test]
    fn interrupted_setup_resumes_but_corruption_starts_over() {
        let expected = b"MZsigned";
        let hash = Sha256::digest(expected).into();
        for corrupt in [false, true] {
            let result = download_verified(expected.len(), &hash, |source, bytes| {
                if source == Source::R2 {
                    if corrupt {
                        bytes.extend_from_slice(b"MZbroken");
                        return Ok(true);
                    }
                    bytes.extend_from_slice(&expected[..3]);
                    return Err("offline".into());
                }
                assert_eq!(bytes.len(), if corrupt { 0 } else { 3 });
                bytes.extend_from_slice(&expected[bytes.len()..]);
                Ok(true)
            })
            .unwrap();
            assert_eq!(result, expected);
        }
        assert!(download_verified(expected.len(), &hash, |_, _| Ok(false)).is_err());
    }

    #[test]
    fn strict_upgrade_only() {
        assert_eq!(newer("v1.10.0", "1.9.8").as_deref(), Some("1.10.0"));
        for bad in [
            "1.2.3",
            "v1.2.2",
            "v01.2.4",
            "v1.3.0-rc",
            "1.2.4/../a",
            "1.2.4+tag",
            "v2.0",
            "1.2.+4",
        ] {
            assert!(newer(bad, "1.2.3").is_none());
        }
    }

    #[test]
    fn no_release_is_distinct_from_current_and_invalid_responses() {
        let guard = TransferGuard::unrestricted();
        let interpret = |body: Option<&[u8]>, preview| super::interpret(body, preview, &guard);
        assert!(matches!(
            interpret(None, false),
            Ok(SoftwareCheck::NoRelease)
        ));
        assert!(matches!(
            interpret(Some(b"[]"), true),
            Ok(SoftwareCheck::NoRelease)
        ));
        assert!(interpret(Some(b"not a release"), false).is_err());
        let past = br#"{"draft":false,"prerelease":false,"assets":[],"tag_name":"v0.0.0"}"#;
        assert!(matches!(
            interpret(Some(past), false),
            Ok(SoftwareCheck::Current)
        ));
        let future =
            br#"[{"draft":false,"prerelease":true,"assets":[],"tag_name":"v99999.1.0-beta.2"}]"#;
        let SoftwareCheck::Available(r) = interpret(Some(future), true).unwrap() else {
            panic!("expected a new preview without downloadable assets");
        };
        assert!(!r.trusted());
        assert!(!r.downloaded());
        assert!(r.predownload().is_err());
    }
    #[test]
    fn preview_tags_are_strictly_ordered_and_opt_in() {
        let release = |tag: &str, preview| Latest {
            tag_name: tag.into(),
            prerelease: preview,
            draft: false,
            assets: vec![],
        };
        let releases = || {
            vec![
                release("v1.2.0-beta.9", true),
                release("v1.2.0-rc.1", true),
                release("v1.2.0-beta.10", true),
                release("v1.1.0", false),
                release("v2.0.0-rc.2", false),
                release("v2.0.0", true),
                Latest {
                    draft: true,
                    ..release("v9.0.0", false)
                },
            ]
        };
        assert!(selected(vec![], false).is_none());
        assert!(selected(vec![release("v1.2.0-beta.1", true)], false).is_none());
        assert_eq!(selected(releases(), false).unwrap().tag_name, "v1.1.0");
        assert_eq!(selected(releases(), true).unwrap().tag_name, "v1.2.0-rc.1");
        assert!(newer("v1.2.0-beta.10", "1.2.0-beta.9").is_some());
        assert!(newer("v1.2.0", "1.2.0-rc.9").is_some());
        assert!(newer("v1.2.0-beta.11", "1.2.0").is_none());
        for tag in [
            "1.2.0-beta.1",
            "v1.2.0-rc.01",
            "v1.2.0-rc.-1",
            "v1.2.0-rc.2+test",
            "v1.2.0-beta.2.3",
            "v1.2.0-alpha.1",
        ] {
            assert!(newer(tag, "1.1.0").is_none());
        }
    }

    #[test]
    fn predownload_cache_is_bound_to_the_exact_asset() {
        let path = std::env::temp_dir().join(format!(
            "batteryhub-installer-{}-{}.test",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let data = b"MZtest-fixture";
        let hash = Sha256::digest(data).into();
        replace(&path, data).unwrap();
        assert_eq!(
            cached_setup(&path, data.len(), &hash).as_deref(),
            Some(data.as_slice())
        );
        assert!(cached_setup(&path, data.len() + 1, &hash).is_none());
        replace(&path, b"MZtest-fixturE").unwrap();
        assert!(cached_setup(&path, data.len(), &hash).is_none());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn redirect_policy() {
        let path = "/github-production-release-asset/12345/file?sig=abc%20def";
        assert!(
            asset_redirect(&format!(
                "https://release-assets.githubusercontent.com{path}"
            ))
            .is_some()
        );
        for origin in [
            "http://objects.githubusercontent.com",
            "https://github.com.example.com",
            "https://objects.githubusercontent.com@evil.test",
            "https://objects.githubusercontent.com:80",
            "https://evil.test",
        ] {
            assert!(asset_redirect(&format!("{origin}{path}")).is_none());
        }
    }
    #[test]
    fn signature_binds_filename_and_hash() {
        // Deterministic unit-test key only. No corresponding production key.
        let signer = SigningKey::from_bytes(&[0x42; 32]);
        let data = b"MZtest-fixture";
        let name = "BatteryHub-1.0.0-windows-x64-Setup.exe";
        let checksum = format!("{:x}  {name}\r\n", Sha256::digest(data)).into_bytes();
        let mut proof = Proof {
            size: data.len(),
            signature: signer.sign(&checksum),
            checksum,
        };
        let key = signer.verifying_key();
        let hash = proof.digest(&key, name).unwrap();
        assert!(valid_setup(data, data.len(), &hash));
        assert!(!valid_setup(b"MZtest-fixturE", data.len(), &hash));
        assert!(
            proof
                .digest(&key, "BatteryHub-1.0.1-windows-x64-Setup.exe")
                .is_none()
        );
        proof.checksum[0] ^= 1;
        assert!(proof.digest(&key, name).is_none());
    }
    #[test]
    fn unsigned_release_cannot_launch() {
        let r = Release {
            version: "999.0.0".into(),
            tag: "v999.0.0".into(),
            proof: None,
        };
        assert!(!r.trusted());
        assert!(r.verified().is_none());
    }
}
