//! Same-user logon. Only the immutable, per-SID Program Files installation
//! may register a highest-available task. Portable copies use the user's Run key.
use super::platform::elevation;
use std::{
    env, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows::{
    Win32::{
        Foundation::{RPC_E_CHANGED_MODE, VARIANT_BOOL},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            TaskScheduler::*,
            Variant::VARIANT,
        },
        UI::Shell::{FOLDERID_ProgramFilesX64, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::{BSTR, Interface, PWSTR},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT},
        *,
    },
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
};
mod migration;

const SOURCE: &str = "BigTiger.BatteryHub.Login.v1";
fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "BatteryHub login task or installation identity mismatch",
    )
}

fn program_files() -> io::Result<PathBuf> {
    // SAFETY: use the native known folder, never a caller-provided environment variable.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_ProgramFilesX64, KF_FLAG_DEFAULT, None)?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(s.map_err(io::Error::other)?))
    }
}

fn trusted(sid: PSID) -> bool {
    // SAFETY: SID belongs to the live descriptor returned by Windows.
    unsafe {
        if IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            || IsWellKnownSid(sid, WinLocalSystemSid) != 0
        {
            return true;
        }
        let mut s = null_mut();
        if ConvertSidToStringSidW(sid, &mut s) == 0 {
            return false;
        }
        let value = PWSTR(s).to_string();
        LocalFree(s.cast());
        value.is_ok_and(|v| v == "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464")
    }
}

fn protected(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(denied());
    }
    let name = windows::core::HSTRING::from(path.as_os_str());
    let (mut owner, mut acl, mut descriptor) = (null_mut(), null_mut(), null_mut());
    // SAFETY: all returned pointers are borrowed from descriptor until LocalFree.
    // Do not assume that a custom ACL underneath Program Files is safe.
    unsafe {
        let code = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        );
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let ok = !owner.is_null()
            && trusted(owner)
            && !acl.is_null()
            && (0..(*acl).AceCount).all(|i| {
                let mut ptr = null_mut();
                if GetAce(acl, i.into(), &mut ptr) == 0 {
                    return false;
                }
                let head = &*ptr.cast::<ACE_HEADER>();
                if u32::from(head.AceFlags) & INHERIT_ONLY_ACE != 0 || head.AceType == 1 {
                    return true;
                }
                if head.AceType != 0 || usize::from(head.AceSize) < size_of::<ACCESS_ALLOWED_ACE>()
                {
                    return false;
                }
                let ace = &*ptr.cast::<ACCESS_ALLOWED_ACE>();
                // Generic write/all, DELETE, WRITE_DAC/OWNER, write/append, EA,
                // delete child, write attributes.
                ace.Mask & 0x500d_0156 == 0
                    || trusted(std::ptr::addr_of!(ace.SidStart).cast_mut().cast())
            });
        LocalFree(descriptor);
        if ok { Ok(()) } else { Err(denied()) }
    }
}

struct Login {
    sid: String,
    name: BSTR,
    exe: String,
}
fn target(base: &Path, sid: &str) -> PathBuf {
    base.join("BigTiger")
        .join(sid)
        .join("BatteryHub")
        .join("BatteryHub.exe")
}
pub(super) fn installed_target() -> io::Result<PathBuf> {
    Ok(target(&program_files()?, &batteryhub::account::user_sid()?))
}

pub(super) fn installed() -> io::Result<bool> {
    let exe = env::current_exe()?;
    Ok(exe.as_os_str().eq_ignore_ascii_case(
        target(&program_files()?, &batteryhub::account::user_sid()?).as_os_str(),
    ))
}

#[derive(PartialEq, Copy, Clone)]
pub(super) enum Action {
    Status,
    Enable,
    Create,
    Remove,
    Launch,
}

fn xml(sid: &str, exe: &str) -> String {
    let exe = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<Task version="1.3" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Author>BigTiger</Author><Source>{SOURCE}</Source></RegistrationInfo>
<Triggers><LogonTrigger><UserId>{sid}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="User"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>
<Actions Context="User"><Exec><Command>{exe}</Command><Arguments>--tray</Arguments></Exec></Actions>
</Task>"#
    )
}

// Scheduler can return a SID or its resolved DOMAIN\user name.
fn same_user(name: &BSTR, sid: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    if name == sid {
        return true;
    }
    let mut storage = [0u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut bytes = size_of_val(&storage) as u32;
    let mut domain = [0u16; 256];
    let mut chars = domain.len() as u32;
    let mut kind = 0;
    let mut raw = null_mut();
    // SAFETY: storage lives until after string conversion, sizes are in bytes
    // for the SID and UTF-16 units for the domain.
    unsafe {
        let ptr = storage.as_mut_ptr().cast();
        if LookupAccountNameW(
            std::ptr::null(),
            name.as_ptr(),
            ptr,
            &mut bytes,
            domain.as_mut_ptr(),
            &mut chars,
            &mut kind,
        ) == 0
            || ConvertSidToStringSidW(ptr, &mut raw) == 0
        {
            return false;
        }
        let value = PWSTR(raw).to_string();
        LocalFree(raw.cast());
        value.is_ok_and(|v| v == sid)
    }
}

impl Login {
    fn check(&self, task: &IRegisteredTask) -> io::Result<bool> {
        // SAFETY: COM objects live in the current apartment. Values returned
        // through out parameters are owned by the BSTR wrappers.
        unsafe {
            let def = task.Definition()?;
            let mut source = BSTR::new();
            def.RegistrationInfo()?.Source(&mut source)?;
            let actions = def.Actions()?;
            let triggers = def.Triggers()?;
            let (mut n, mut m) = (0, 0);
            actions.Count(&mut n)?;
            triggers.Count(&mut m)?;
            if source != SOURCE || n != 1 || m != 1 {
                return Err(denied());
            }
            let action: IExecAction = actions.get_Item(1)?.cast()?;
            let trigger: ILogonTrigger = triggers.get_Item(1)?.cast()?;
            let (mut path, mut args, mut dir) = (BSTR::new(), BSTR::new(), BSTR::new());
            action.Path(&mut path)?;
            action.Arguments(&mut args)?;
            action.WorkingDirectory(&mut dir)?;
            let mut level = TASK_RUNLEVEL_TYPE::default();
            let mut logon = TASK_LOGON_TYPE::default();
            let principal = def.Principal()?;
            principal.RunLevel(&mut level)?;
            principal.LogonType(&mut logon)?;
            let mut enabled = VARIANT_BOOL::default();
            trigger.Enabled(&mut enabled)?;
            let (mut user, mut who) = (BSTR::new(), BSTR::new());
            principal.UserId(&mut user)?;
            trigger.UserId(&mut who)?;
            if !same_user(&user, &self.sid)
                || !same_user(&who, &self.sid)
                || level != TASK_RUNLEVEL_HIGHEST
                || logon != TASK_LOGON_INTERACTIVE_TOKEN
                || !path.to_string().eq_ignore_ascii_case(&self.exe)
                || args != "--tray"
                || !dir.is_empty()
            {
                return Err(denied());
            }
            Ok(task.Enabled()?.as_bool() && enabled.as_bool())
        }
    }
    fn execute(&self, op: Action) -> io::Result<&'static str> {
        // SAFETY: connected only to the local service; no password or caller
        // supplied arguments. The task accepts no substitution parameters.
        unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let root = service.GetFolder(&BSTR::from("\\"))?;
            let existing = match root.GetTask(&self.name) {
                Ok(task) => Some(task),
                Err(e) if e.code().0 as u32 == 0x80070002 => None,
                Err(e) => return Err(e.into()),
            };
            if let Some(task) = existing {
                if op == Action::Create {
                    return Err(denied());
                }
                let on = self.check(&task)?;
                match op {
                    Action::Remove => {
                        root.DeleteTask(&self.name, 0)?;
                        return Ok("off");
                    }
                    Action::Launch if on => {
                        task.Run(&empty)?;
                    }
                    Action::Enable if !on => return Ok("disabled"),
                    _ => {}
                }
                return Ok(if on { "on" } else { "disabled" });
            }
            if !matches!(op, Action::Enable | Action::Create) {
                return Ok("off");
            }
            // CREATE, not CREATE_OR_UPDATE: never replace another registration.
            let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGX;;;{})", self.sid);
            let task = root.RegisterTask(
                &self.name,
                &BSTR::from(xml(&self.sid, &self.exe)),
                TASK_CREATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0,
                &VARIANT::from(self.sid.as_str()),
                &empty,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &VARIANT::from(sddl.as_str()),
            )?;
            match self.check(&task) {
                Ok(true) => Ok("on"),
                other => {
                    root.DeleteTask(&self.name, 0)?;
                    other.and(Err(denied()))
                }
            }
        }
    }
}

pub(super) fn task(op: Action) -> io::Result<&'static str> {
    let sid = batteryhub::account::user_sid()?;
    let base = program_files()?;
    let exe = target(&base, &sid);
    if matches!(op, Action::Enable | Action::Create | Action::Launch) && !installed()? {
        return Err(denied());
    }
    if matches!(op, Action::Enable | Action::Create | Action::Remove) && !elevation::is_admin() {
        return Err(denied());
    }
    batteryhub::account::desktop_needs_elevation()?;
    if matches!(op, Action::Enable | Action::Create | Action::Launch) {
        for path in exe.ancestors().take_while(|p| *p != base) {
            protected(path)?
        }
    }
    let login = Login {
        name: BSTR::from(format!("BatteryHub Login {sid}")),
        sid,
        exe: exe.to_str().ok_or_else(denied)?.to_owned(),
    };
    // SAFETY: balance successful apartment initialization, including S_FALSE.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if hr != RPC_E_CHANGED_MODE {
            hr.ok()?
        }
        let result = login.execute(op);
        if hr.is_ok() {
            CoUninitialize()
        }
        result
    }
}

pub(crate) fn command(mode: &str) -> Option<u8> {
    if mode == "--login-plan" {
        return Some(if migration::eligible().is_ok() { 0 } else { 10 });
    }
    if let Some(flags) = mode.strip_prefix("--login-migrate=") {
        return Some(if migration::apply(flags).is_ok() {
            0
        } else {
            10
        });
    }
    let op = match mode {
        "--login-enable" => Action::Enable,
        "--login-remove" => Action::Remove,
        "--login-status" => Action::Status,
        _ => return None,
    };
    Some(match task(op) {
        Ok("on") if op == Action::Status => 1,
        Ok("disabled") => 2,
        Ok(_) => 0,
        Err(_) => 10,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_is_per_account_and_cannot_be_selected_by_cli() {
        let base = Path::new(r"C:\Program Files");
        let a = target(base, "S-1-5-21-1");
        assert_ne!(a, target(base, "S-1-5-21-2"));
        assert_eq!(
            a,
            Path::new(r"C:\Program Files\BigTiger\S-1-5-21-1\BatteryHub\BatteryHub.exe")
        );
        assert_eq!(command("--login-enable other.exe"), None);
        assert!(!installed().unwrap());
        assert!(task(Action::Enable).is_err());
        assert!(task(Action::Launch).is_err());
    }
    #[test]
    fn only_logon_of_owner_with_fixed_tray_action() {
        let body = xml("S-1-5-21-1", r"C:\A&B\BatteryHub.exe");
        assert_eq!(body.matches("<UserId>S-1-5-21-1</UserId>").count(), 2);
        assert_eq!(body.matches("<Exec>").count(), 1);
        assert!(body.contains(
            r"<Command>C:\A&amp;B\BatteryHub.exe</Command><Arguments>--tray</Arguments>"
        ));
        assert!(!body.contains("$("));
        assert!(body.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(body.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    }
    #[test]
    fn owner_must_match_current_user() {
        let sid = batteryhub::account::user_sid().unwrap();
        assert!(same_user(&BSTR::from(sid.as_str()), &sid));
        assert!(!same_user(&BSTR::new(), &sid));
        assert!(!same_user(&BSTR::from("S-1-0-0"), &sid));
    }
}
