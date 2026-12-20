//! Optional, per-task local battery reference. The UI Automation worker never
//! returns a window title, a fragment of UI text, or an unlabelled number.
use super::{Result, Task, active, guard};
use serde_json::Value;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::Accessibility::{
        CUIAutomation8, IUIAutomation2, IUIAutomationElement, TreeScope_Descendants,
        UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
        UIA_ProcessIdPropertyId, UIA_TextControlTypeId,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible,
};

const PREPARE: Duration = Duration::from_secs(5);
const INTERVAL: Duration = Duration::from_secs(60);
const NO_LABEL: &str = "没有找到唯一的可见电量百分比，请显示厂商软件的电量页后重试。";
const LOST: &str = "目标窗口已关闭、隐藏或变更，已停止比对。";
const UNAVAILABLE: &str = "无法安全读取该窗口，请使用厂商软件显示的百分比进行比对。";
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Window {
    generation: u64,
    hwnd: usize,
    pid: u32,
}

// Static labels only. Percentages from sliders, unlabelled controls, decimal
// numbers, thresholds or UI text containing more than one metric are rejected.
fn battery(text: &str) -> Option<u64> {
    if text.chars().count() > 96 || text.chars().any(char::is_control) {
        return None;
    }
    let line: String = text
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '％' => '%',
            _ => c.to_ascii_lowercase(),
        })
        .collect();
    if !["电量", "电池", "battery"].iter().any(|s| line.contains(s))
        || [
            "音量",
            "增益",
            "亮度",
            "音效",
            "信号",
            "音频",
            "上限",
            "阈值",
            "提醒",
            "预警",
            "保护",
            "警报",
            "低于",
            "健康",
            "寿命",
            "容量",
            "限制",
            "更新",
            "固件",
            "进度",
            "目标",
            "volume",
            "brightness",
            "gain",
            "threshold",
            "alert",
            "signal",
            "warning",
            "update",
            "firmware",
            "health",
            "limit",
            "target",
            "below",
            "capacity",
            "progress",
            "wear",
            "notify",
            "protection",
            "sensitivity",
            "audio",
            "battery saver",
            "balance",
            "mute",
            "预计",
            "节能",
        ]
        .iter()
        .any(|s| line.contains(s))
    {
        return None;
    }
    let (before, after) = line.split_once('%')?;
    if after.contains('%') {
        return None;
    }
    let before = before.trim_end();
    let start = before.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &before[start.len()..];
    if digits.is_empty()
        || digits.len() > 3
        || (digits.len() > 1 && digits.starts_with('0'))
        || start.ends_with(['.', ',', '-', '+', '－', '．', '−', '，'])
    {
        return None;
    }
    // Ensure the label adjacent to the value is a battery label. Allow a
    // product name before it, but never a second metric between the two.
    let prefix = start.trim_end_matches(|c: char| c.is_whitespace() || ":：=（(".contains(c));
    let suffix = after.trim_start_matches(|c: char| c.is_whitespace() || ":：=）)".contains(c));
    if ![
        "电量",
        "电池",
        "电池剩余",
        "剩余电量",
        "电池电量",
        "battery",
        "battery level",
        "battery remaining",
        "battery charge",
        "remaining battery",
    ]
    .iter()
    .any(|s| prefix.ends_with(s) || suffix.starts_with(s))
    {
        return None;
    }
    digits.parse::<u64>().ok().filter(|n| *n <= 100)
}

impl Window {
    fn bind(&mut self) -> Option<()> {
        // SAFETY: query only the foreground HWND after the UI countdown.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null()
            || hwnd == unsafe { GetDesktopWindow() }
            || hwnd == unsafe { GetShellWindow() }
        {
            return None;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        self.hwnd = hwnd as usize;
        self.pid = pid;
        self.valid().then_some(())
    }

    fn valid(&self) -> bool {
        let hwnd = self.hwnd as *mut _;
        let mut pid = 0;
        // SAFETY: system window queries accept potentially expired HWNDs.
        unsafe {
            IsWindow(hwnd) != 0
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && pid == self.pid
        }
    }
}

fn session<T>(token: &str, generation: u64, action: impl FnOnce(&mut Task) -> T) -> Option<T> {
    let mut slot = guard().ok()?;
    let t = active(&mut slot).ok()?;
    if t.id != token || t.watching?.generation != generation {
        return None;
    }
    Some(action(t))
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: created only after successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() }
    }
}

fn observe(
    uia: &IUIAutomation2,
    original: &IUIAutomationElement,
    w: Window,
    token: &str,
) -> Option<u64> {
    if !w.valid() {
        return None;
    }
    let started = Instant::now();
    // SAFETY: all COM objects and BSTRs remain on this MTA thread. UIA is
    // scoped to this HWND and filtered before requesting the Name property.
    unsafe {
        let root = uia.ElementFromHandle(HWND(w.hwnd as _)).ok()?;
        if !uia.CompareElements(&root, original).ok()?.as_bool()
            || root.CurrentProcessId().ok()? as u32 != w.pid
            || root.CurrentNativeWindowHandle().ok()?.0 as usize != w.hwnd
        {
            return None;
        }
        let mut filter = uia
            .CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TextControlTypeId.0.into())
            .ok()?;
        for (id, val) in [
            (UIA_ProcessIdPropertyId, (w.pid as i32).into()),
            (UIA_IsPasswordPropertyId, false.into()),
            (UIA_IsOffscreenPropertyId, false.into()),
        ] {
            let cond = uia.CreatePropertyCondition(id, &val).ok()?;
            filter = uia.CreateAndCondition(&filter, &cond).ok()?;
        }
        let labels = root.FindAll(TreeScope_Descendants, &filter).ok()?;
        let count = labels.Length().ok()?;
        if !(1..=256).contains(&count) {
            return None;
        }
        let mut pct = None;
        for i in 0..count {
            if started.elapsed() > Duration::from_secs(5) || !w.valid() {
                return None;
            }
            session(token, w.generation, |_| ())?;
            let label = labels.GetElement(i).ok()?;
            if label.CurrentControlType().ok()? != UIA_TextControlTypeId
                || label.CurrentIsPassword().ok()?.as_bool()
                || label.CurrentIsOffscreen().ok()?.as_bool()
                || label.CurrentProcessId().ok()? as u32 != w.pid
            {
                continue;
            }
            let bounds = label.CurrentBoundingRectangle().ok()?;
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                continue;
            }
            let name = label.CurrentName().ok()?;
            if name.len() > 192 {
                continue;
            }
            if let Some(n) = battery(&name.to_string())
                && pct.replace(n).is_some()
            {
                return None;
            }
        }
        pct.filter(|_| w.valid())
    }
}

fn wait(token: &str, w: Window, delay: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < delay {
        if session(token, w.generation, |_| ()).is_none() {
            return false;
        }
        if w.hwnd != 0 && !w.valid() {
            return false;
        }
        thread::sleep(Duration::from_millis(200).min(delay.saturating_sub(start.elapsed())));
    }
    session(token, w.generation, |_| ()).is_some()
}

fn run(token: &str, mut w: Window, mut kind: Option<&str>) -> Option<&'static str> {
    if !wait(token, w, PREPARE) {
        return None;
    }
    w.bind()?;
    session(token, w.generation, |t| {
        t.watching = Some(w);
        t.log("已绑定选定窗口，仅在本机比对电量。")
    })?;
    // SAFETY: a new worker initializes exactly one MTA and drops UIA objects
    // before the apartment guard. No task lock is held during any UIA call.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()? };
    let _apartment = Apartment;
    let (uia, original) = unsafe {
        let uia: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        uia.SetConnectionTimeout(1500).ok()?;
        uia.SetTransactionTimeout(1500).ok()?;
        let root = uia.ElementFromHandle(HWND(w.hwnd as _)).ok()?;
        (uia, root)
    };
    let mut previous = None;
    loop {
        if !w.valid() {
            return Some(LOST);
        }
        let Some(n) = observe(&uia, &original, w, token) else {
            return Some(if w.valid() { NO_LABEL } else { LOST });
        };
        if previous != Some(n) {
            previous = Some(n);
            let keep = session(token, w.generation, |t| {
                if n == 0 {
                    t.log("参考读数为 0%，等待非零电量后再比对。");
                    return true;
                }
                if let Err(e) = t.compare_reference(n, "", &[], kind.take()) {
                    t.log(e);
                    t.watching = None;
                    return false;
                }
                if let Err(e) = t.save() {
                    t.log(e);
                    t.watching = None;
                    return false;
                }
                t.watching == Some(w)
            })?;
            if !keep {
                return None;
            }
        }
        if !wait(token, w, INTERVAL) {
            return Some(LOST);
        }
    }
}

pub(super) fn begin(token: String, kind: Option<String>) -> Result<Value> {
    let w = Window {
        generation: NEXT.fetch_add(1, Ordering::Relaxed),
        hwnd: 0,
        pid: 0,
    };
    let view = {
        let mut slot = guard()?;
        let task = active(&mut slot)?;
        if task.id != token {
            return Err("任务编号无效".into());
        }
        if !task.draft.components.is_empty() {
            return Err("多部件请分别比对参考电量".into());
        }
        if task.watching.is_some() {
            return Err("已在比对窗口电量".into());
        }
        task.watching = Some(w);
        task.log("请在 5 秒内切换到厂商软件显示电量的窗口。");
        task.view()
    };
    let key = token.clone();
    let worker = thread::Builder::new()
        .name("battery-reference".into())
        .spawn(move || {
            let message = run(&key, w, kind.as_deref()).unwrap_or(UNAVAILABLE);
            session(&key, w.generation, |t| {
                t.watching = None;
                t.log(message)
            });
        });
    if worker.is_err() {
        session(&token, w.generation, |t| t.watching = None);
        return Err(UNAVAILABLE.into());
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_one_explicit_battery_label() {
        for (s, pct) in [
            ("Mouse Battery: 71%", 71),
            ("耳机电池电量：８５％", 85),
            ("100% Battery", 100),
            ("剩余电量 0 %", 0),
            ("Battery level: 6 %", 6),
        ] {
            assert_eq!(battery(s), Some(pct), "{s}")
        }
    }
    #[test]
    fn ignores_ambiguous_unlabelled_and_non_battery_metrics() {
        for s in [
            "",
            "50%",
            "音量 45%",
            "Battery volume 79%",
            "Battery health 85%",
            "电池保护上限 80%",
            "Battery: 101%",
            "Battery: -4%",
            "电池 89.5%",
            "Battery: 50% / 70%",
            "Battery RGB 90%",
            "Battery 80% Volume 15",
            "Battery: 005%",
            "Battery\n72%",
        ] {
            assert_eq!(battery(s), None, "{s}")
        }
    }
}
