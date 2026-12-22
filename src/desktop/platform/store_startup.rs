//! Packaged apps use the manifest startup task, not a versioned path in HKCU.
use std::{io, sync::Mutex};
use windows::{
    ApplicationModel::{StartupTask, StartupTaskState},
    core::HSTRING,
};

static STATUS: Mutex<Option<&'static str>> = Mutex::new(None);

fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from("BatteryHubLogin"))?.join()
}

pub(in crate::desktop) fn startup_status() -> &'static str {
    let mut cache = STATUS.lock().unwrap_or_else(|p| p.into_inner());
    cache.get_or_insert_with(|| match task().and_then(|task| task.State()) {
        Ok(StartupTaskState::Enabled) => "on",
        Ok(StartupTaskState::EnabledByPolicy) => "external",
        Ok(StartupTaskState::Disabled) => "off",
        Ok(StartupTaskState::DisabledByUser | StartupTaskState::DisabledByPolicy) => "disabled",
        _ => "unknown",
    })
}

pub(in crate::desktop) fn refresh_startup() {
    *STATUS.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

pub(in crate::desktop) fn set_startup(enabled: bool) -> io::Result<()> {
    let task = task().map_err(io::Error::other)?;
    if enabled {
        let state = task
            .RequestEnableAsync()
            .and_then(|request| request.join())
            .map_err(io::Error::other)?;
        if !matches!(
            state,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        ) {
            return Err(io::Error::other("请在 Windows 启动应用中管理此项"));
        }
    } else {
        task.Disable().map_err(io::Error::other)?;
    }
    Ok(())
}
