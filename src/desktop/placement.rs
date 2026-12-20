//! Query Explorer on a worker. Do not call cross-process accessibility APIs
//! while handling input, painting, or holding the desktop state borrow.
use super::*;
use windows::Win32::{
    Foundation::HWND as WinHwnd,
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        Variant::VARIANT,
    },
    UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ButtonControlTypeId,
        UIA_ControlTypePropertyId,
    },
};

type Slots = std::collections::BTreeMap<usize, Vec<(i32, i32)>>;
#[derive(Default)]
pub(super) struct Placement {
    slots: Slots,
    pending: Option<mpsc::Receiver<Slots>>,
    checked: Option<Instant>,
}
pub(super) fn bars() -> Vec<HWND> {
    unsafe {
        let main = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        let mut bars = vec![main];
        let mut last = null_mut();
        loop {
            last = FindWindowExW(
                null_mut(),
                last,
                wide("Shell_SecondaryTrayWnd").as_ptr(),
                null(),
            );
            if last.is_null() || bars.len() >= 16 {
                break;
            }
            bars.push(last);
        }
        bars
    }
}

fn measure(inputs: Vec<usize>) -> Slots {
    let mut slots = Slots::new();
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return slots;
        }
        if let Ok(uia) =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        {
            for bar in inputs {
                let Ok(root) = uia.ElementFromHandle(WinHwnd(bar as _)) else {
                    continue;
                };
                let Ok(check) = uia.CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &VARIANT::from(UIA_ButtonControlTypeId.0),
                ) else {
                    continue;
                };
                let Ok(items) = root.FindAll(TreeScope_Descendants, &check) else {
                    continue;
                };
                let bounds = rect(bar as HWND);
                let mut buttons = Vec::new();
                for i in 0..items.Length().unwrap_or(0).min(256) {
                    if let Ok(r) = items
                        .GetElement(i)
                        .and_then(|el| el.CurrentBoundingRectangle())
                        && r.left < r.right
                        && r.right > bounds.left
                        && r.left < bounds.right
                        && r.top < bounds.bottom
                        && r.bottom > bounds.top
                    {
                        buttons.push((r.left, r.right));
                    }
                }
                buttons.sort_unstable();
                slots.insert(bar, buttons);
            }
        }
        CoUninitialize();
    }
    slots
}

impl Placement {
    pub fn tick(&mut self, force: bool) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(slots) => {
                    self.pending = None;
                    changed = self.slots != slots;
                    self.slots = slots
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => self.pending = None,
            }
        }
        if force
            || self
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(12))
        {
            let handles = bars().into_iter().map(|h| h as usize).collect();
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            self.checked = Some(Instant::now());
            thread::spawn(move || {
                let _ = tx.send(measure(handles));
            });
        }
        changed
    }
    pub fn spot(&self, bar: HWND, begin: i32, end: i32, width: i32, pad: i32) -> Option<i32> {
        let items = self.slots.get(&(bar as usize))?;
        if items.is_empty() {
            return None;
        }
        free_space(items, begin, end, width, pad)
    }
}
fn free_space(items: &[(i32, i32)], begin: i32, end: i32, width: i32, pad: i32) -> Option<i32> {
    let mut right = end;
    for &(start, stop) in items.iter().rev() {
        if start >= right {
            continue;
        }
        if stop + pad <= right - width {
            break;
        }
        right = right.min(start - pad);
    }
    (right - width >= begin).then_some(right - width)
}

#[cfg(test)]
mod tests {
    use super::free_space;
    #[test]
    fn avoids_pinned_buttons_and_tray() {
        let buttons = [(40, 75), (302, 360), (360, 410), (500, 560)];
        assert_eq!(free_space(&buttons, 0, 650, 80, 4), Some(570));
        assert_eq!(free_space(&buttons, 0, 650, 100, 4), Some(198));
        assert_eq!(free_space(&buttons, -100, 650, 300, 4), None);
        assert_eq!(
            free_space(&[(-1800, -1750)], -1920, -120, 200, 8),
            Some(-320)
        );
    }
}
