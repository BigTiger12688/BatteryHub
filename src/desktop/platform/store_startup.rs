//! Packaged apps use the manifest startup task, not a versioned path in HKCU.
use std::io;
use windows::{
    ApplicationModel::{StartupTask, StartupTaskState},
    core::HSTRING,
};

fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from("BatteryHubLogin"))?.join()
}

pub(super) fn read_status() -> super::StartupStatus {
    let status = match task().and_then(|task| task.State()) {
        Ok(StartupTaskState::Enabled) => "on",
        Ok(StartupTaskState::EnabledByPolicy) => "external",
        Ok(StartupTaskState::Disabled) => "off",
        Ok(StartupTaskState::DisabledByUser | StartupTaskState::DisabledByPolicy) => "disabled",
        _ => "unknown",
    };
    (status, None)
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
