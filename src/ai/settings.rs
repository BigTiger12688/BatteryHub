//! Persist only the DPAPI envelope. Extra entropy binds it to a canonical
//! endpoint, including port and path, even if ai.json is edited out of band.
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

const BAD_ADDRESS: &str =
    "请填写 HTTPS 服务地址，不含密钥、用户名、查询参数或片段。本机服务可用 HTTP。";
const BAD_SETTINGS: &str = "无法读取 AI 设置，请清除后重新填写。";
const BAD_KEY: &str = "无法使用此密钥，请用当前 Windows 账号重新填写。";
const WRITE_FAILED: &str = "无法保存 AI 设置，请检查本地目录权限。";
const MAX_FILE: u64 = 32 * 1024;
const MISMATCH: &str = "接口地址与所选格式不匹配，请核对 API 地址。";
const MODEL: &str = "请填写服务商提供的模型 ID。";

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Format {
    #[default]
    ChatCompletions,
    Responses,
    Anthropic,
    Gemini,
}

impl Format {
    fn default_url(self) -> &'static str {
        match self {
            Self::ChatCompletions | Self::Responses => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
        }
    }

    pub fn suffix(self, model: &str) -> String {
        match self {
            Self::ChatCompletions => "/chat/completions".into(),
            Self::Responses => "/responses".into(),
            Self::Anthropic => "/messages".into(),
            Self::Gemini => format!("/models/{model}:generateContent"),
        }
    }

    fn binding(self, base_url: &str) -> String {
        match self {
            // Keep existing Chat Completions envelopes readable. The other
            // protocols have separate DPAPI domains, even on one gateway.
            Self::ChatCompletions => base_url.into(),
            Self::Responses => format!("responses|{base_url}"),
            Self::Anthropic => format!("anthropic|{base_url}"),
            Self::Gemini => format!("gemini|{base_url}"),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Stored {
    #[serde(default)]
    pub format: Format,
    pub base_url: String,
    pub model: String,
    protected: Vec<u8>,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            format: Format::default(),
            base_url: Format::default().default_url().into(),
            model: String::new(),
            protected: Vec::new(),
        }
    }
}

pub(super) struct Credentials {
    pub format: Format,
    pub base_url: String,
    pub model: String,
    pub key: Zeroizing<String>,
}

pub(super) fn path() -> PathBuf {
    crate::monitor::data_dir().join("ai.json")
}

fn address(input: &str, format: Format, model: &str) -> Result<(String, bool), String> {
    let raw = input.trim().trim_end_matches('/');
    let (scheme, rest) = raw.split_once("://").ok_or(BAD_ADDRESS)?;
    if raw.len() > 512
        || !matches!(scheme, "https" | "http")
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":/._-~[]".contains(&b))
        || rest.split('/').any(|s| {
            matches!(s, "" | "." | "..")
                || s.to_ascii_lowercase().starts_with("sk-")
                || s.starts_with("AIza")
        })
    {
        return Err(BAD_ADDRESS.into());
    }
    let mut url = Url::parse(raw).map_err(|_| BAD_ADDRESS)?;
    let host = url.host_str().ok_or(BAD_ADDRESS)?;
    let local = host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !local && scheme != "https" {
        return Err(BAD_ADDRESS.into());
    }
    // Pin HTTP localhost to a literal address as well as disabling proxies.
    if scheme == "http" && host == "localhost" {
        url.set_host(Some("127.0.0.1")).map_err(|_| BAD_ADDRESS)?;
    }
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix(&format.suffix(model)).unwrap_or(path);
    if [
        "/responses",
        "/chat/completions",
        "/messages",
        ":generateContent",
        "/models",
    ]
    .iter()
    .any(|s| path.ends_with(s))
    {
        return Err(MISMATCH.into());
    }
    let normalized = match (url.host_str(), path) {
        (Some("api.openai.com" | "api.anthropic.com"), "") => "/v1".to_owned(),
        (Some("generativelanguage.googleapis.com"), "") => "/v1beta".to_owned(),
        _ => path.to_owned(),
    };
    url.set_path(&normalized);
    Ok((url.as_str().trim_end_matches('/').to_owned(), local))
}

fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && !model.to_ascii_lowercase().starts_with("sk-")
        && !model.starts_with("AIza")
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_.:-".contains(&b))
}

fn model_id(value: &str, format: Format) -> Result<&str, String> {
    let id = if format == Format::Gemini {
        let id = value.strip_prefix("models/").unwrap_or(value);
        if id.contains(['/', ':']) || id.starts_with('.') {
            return Err(MODEL.into());
        }
        id
    } else {
        value
    };
    if !valid_model(id) {
        return Err(MODEL.into());
    }
    Ok(id)
}

fn protect(input: &[u8], endpoint: &str, encrypt: bool) -> Result<Zeroizing<Vec<u8>>, String> {
    let bind = format!("BatteryHub:ai:v1:{endpoint}");
    let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Both DPAPI inputs are read-only and bounded by the file/key
    // limits. DPAPI allocates its result with LocalAlloc. No machine-wide key.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &blob(input),
                null(),
                &blob(bind.as_bytes()),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &blob(input),
                null_mut(),
                &blob(bind.as_bytes()),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(BAD_KEY.into());
        }
        let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let owned = Zeroizing::new(slice.to_vec());
        slice.zeroize();
        LocalFree(output.pbData.cast());
        Ok(owned)
    }
}

fn field(data: &mut Value, name: &str) -> Result<String, String> {
    match data.get_mut(name).map(Value::take) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(v)) => Ok(v),
        _ => Err("请检查 AI 设置的填写格式。".into()),
    }
}

impl Stored {
    pub fn has_key(&self) -> bool {
        !self.protected.is_empty()
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(BAD_SETTINGS.into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| BAD_SETTINGS)?;
        if bytes.len() > MAX_FILE as usize {
            return Err(BAD_SETTINGS.into());
        }
        let saved: Self = serde_json::from_slice(&bytes).map_err(|_| BAD_SETTINGS)?;
        if address(&saved.base_url, saved.format, &saved.model)?.0 != saved.base_url
            || model_id(&saved.model, saved.format)? != saved.model
        {
            return Err(BAD_SETTINGS.into());
        }
        Ok(saved)
    }

    pub fn resolve(&self, mut data: Value) -> Result<Credentials, String> {
        if !(data.is_object() || data.is_null()) {
            return Err("AI 设置格式有误。".into());
        }
        let supplied = Zeroizing::new(field(&mut data, "apiKey")?);
        let format = match data.get_mut("format") {
            Some(v) => serde_json::from_value(v.take()).map_err(|_| "不支持此 AI 接口格式。")?,
            None => self.format,
        };
        let endpoint = if data.get("baseUrl").is_some() {
            field(&mut data, "baseUrl")?
        } else if self.format != format {
            // Do not send a new provider's key to the prior provider when
            // a draft changes formats without explicitly naming a gateway.
            format.default_url().to_owned()
        } else {
            self.base_url.clone()
        };
        let model = if data.get("model").is_some() {
            field(&mut data, "model")?.trim().to_owned()
        } else {
            self.model.clone()
        };
        let model = model_id(&model, format)?.to_owned();
        let (base_url, local) = address(&endpoint, format, &model)?;
        let key = if !supplied.trim().is_empty() {
            Zeroizing::new(supplied.trim().to_owned())
        } else if self.has_key() {
            if base_url != self.base_url || format != self.format {
                return Err(
                    "地址或接口格式已更改，请重新输入 API Key。若改用无密钥本机服务，请先清除旧设置。".into(),
                );
            }
            let bytes = protect(&self.protected, &format.binding(&self.base_url), false)?;
            Zeroizing::new(std::str::from_utf8(&bytes).map_err(|_| BAD_KEY)?.to_owned())
        } else if local {
            Zeroizing::new(String::new())
        } else {
            return Err("请先填写 API Key。".into());
        };
        if key.len() > 2048
            || !key.bytes().all(|c| c.is_ascii_graphic())
            || (!key.is_empty()
                && (base_url.contains(key.as_str()) || model.contains(key.as_str())))
        {
            return Err("密钥格式有误，请检查密钥、模型名和地址是否分别填写。".into());
        }
        Ok(Credentials {
            format,
            base_url,
            model,
            key,
        })
    }
}

impl Credentials {
    pub fn save(&self, path: &Path) -> Result<Stored, String> {
        let protected = if self.key.is_empty() {
            Vec::new()
        } else {
            protect(
                self.key.as_bytes(),
                &self.format.binding(&self.base_url),
                true,
            )?
            .to_vec()
        };
        let stored = Stored {
            format: self.format,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            protected,
        };
        let bytes = serde_json::to_vec(&stored).map_err(|_| WRITE_FAILED)?;
        let parent = path.parent().ok_or(WRITE_FAILED)?;
        fs::create_dir_all(parent).map_err(|_| WRITE_FAILED)?;
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(|_| WRITE_FAILED)?;
        let tmp = parent.join(format!("ai-{:016x}.tmp", u64::from_le_bytes(nonce)));
        let mut file = File::create_new(&tmp).map_err(|_| WRITE_FAILED)?;
        let write = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        if write.and_then(|_| fs::rename(&tmp, path)).is_err() {
            let _ = fs::remove_file(tmp);
            return Err(WRITE_FAILED.into());
        }
        Ok(stored)
    }
}

pub(super) fn clear(path: &Path) -> Result<Stored, String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(Stored::default()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Stored::default()),
        Err(_) => Err("无法清除本地 AI 设置，请检查文件权限。".into()),
    }
}
