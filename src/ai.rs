//! User-initiated, single-task model client. There is no background
//! queue, auto-retry, or route for a model to approve or enable a device.
mod protocol;
mod provider;
mod settings;
#[cfg(test)]
mod tests;

use serde_json::{Value, json};
use settings::Stored;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

const REQUEST_LIMIT: u32 = 6;
const TOOL_LIMIT: u32 = 10;
const TOKEN_LIMIT: u32 = 32000;
const TASK_TIMEOUT: Duration = Duration::from_secs(180);
const BUSY: &str = "已有 AI 任务正在运行，请等待完成或取消。";
const CANCELLED: &str = "本次 AI 任务已取消。";
type Result<T> = std::result::Result<T, String>;

struct Job {
    started: Instant,
    running: AtomicBool,
    cancelled: AtomicBool,
    requests: AtomicU32,
    tools: AtomicU32,
    tokens: AtomicU32,
}

impl Job {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            running: AtomicBool::new(true),
            cancelled: AtomicBool::new(false),
            requests: AtomicU32::new(0),
            tools: AtomicU32::new(0),
            tokens: AtomicU32::new(0),
        }
    }

    fn check(&self) -> Result<()> {
        if self.cancelled.load(SeqCst) {
            return Err(CANCELLED.into());
        }
        if self.started.elapsed() >= TASK_TIMEOUT {
            return Err("AI 任务超过 3 分钟，已停止。".into());
        }
        Ok(())
    }
    fn can_send(&self) -> Result<()> {
        self.check()?;
        if self.requests.load(SeqCst) >= REQUEST_LIMIT {
            return Err("已达到 6 次模型请求上限，请核对当前进度。".into());
        }
        if self.tokens.load(SeqCst) >= TOKEN_LIMIT {
            return Err("服务商已报告累计使用至少 32,000 个 token，已停止下一次请求。".into());
        }
        Ok(())
    }
}

// Retain counters for the UI after the worker exits. Do not retain the key,
// session capability, request data, model responses or tool arguments here.
static LAST: Mutex<Option<Arc<Job>>> = Mutex::new(None);
struct Active(Arc<Job>);
impl Active {
    fn begin() -> Result<Self> {
        let mut state = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if state.as_ref().is_some_and(|j| j.running.load(SeqCst)) {
            return Err(BUSY.into());
        }
        let job = Arc::new(Job::new());
        *state = Some(job.clone());
        Ok(Self(job))
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.0.running.store(false, SeqCst);
    }
}

/// The close/exit path must call this directly, without waiting for the worker.
pub fn cancel() {
    if let Some(j) = LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        j.cancelled.store(true, SeqCst)
    }
}

fn view(saved: &Stored, job: Option<&Job>) -> Value {
    json!({
        "format":saved.format,"baseUrl":saved.base_url,"model":saved.model,"hasKey":saved.has_key(),
        "running":job.is_some_and(|j|j.running.load(SeqCst)),
        "requests":job.map_or(0,|j|j.requests.load(SeqCst)),
        "toolCalls":job.map_or(0,|j|j.tools.load(SeqCst)),
        "totalTokens":job.map_or(0,|j|j.tokens.load(SeqCst))
    })
}

/// Synchronous entry point. Dispatch "test" to a blocking worker. A draft
/// connection test never replaces the saved credentials, including on success.
pub fn command(action: &str, data: Value) -> Result<Value> {
    let path = settings::path();
    if action == "cancel" {
        cancel();
    }
    if action == "test" {
        let active = Active::begin()?;
        let saved = Stored::load(&path)?;
        let creds = saved.resolve(data)?;
        provider::execute(&active.0, &creds, None)?;
        active.0.check()?;
        active.0.running.store(false, SeqCst);
        return Ok(view(&saved, Some(&active.0)));
    }
    let mut state = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(action, "save" | "clear") && state.as_ref().is_some_and(|j| j.running.load(SeqCst))
    {
        return Err(BUSY.into());
    }
    let saved = match action {
        "get" | "cancel" => Stored::load(&path)?,
        "save" => Stored::load(&path)?.resolve(data)?.save(&path)?,
        "clear" => {
            let cleared = settings::clear(&path)?;
            *state = None;
            cleared
        }
        _ => return Err("不支持此 AI 操作。".into()),
    };
    Ok(view(&saved, state.as_deref()))
}

/// Run only for the user-authorized onboarding session. The capability stays
/// inside this process, separate from both credentials and model-visible data.
pub fn run(token: &str, context: Value) -> Result<String> {
    if token.is_empty() {
        return Err("请重新选择要分析的设备。".into());
    }
    let active = Active::begin()?;
    let creds = Stored::load(&settings::path())?.resolve(Value::Null)?;
    if context.get("live").is_some() {
        crate::assist::check_destination(token, &creds.base_url)?;
    }
    let result = provider::execute(&active.0, &creds, Some((token, context)))?;
    active.0.check()?;
    Ok(result)
}
