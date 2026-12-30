//! Interactive launch of the bundled, hash-pinned USBPcap installer. No CLI,
//! MCP or webview input is ever interpreted as a path or installer argument.
use batteryhub::localize::translate_builtin;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_INSTALL_USEREXIT,
            ERROR_SUCCESS_REBOOT_INITIATED, ERROR_SUCCESS_REBOOT_REQUIRED, GetLastError, HWND,
            LocalFree, WAIT_OBJECT_0,
        },
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo,
            GetDriveTypeW, GetFileInformationByHandle, GetVolumeInformationW,
            SetFileInformationByHandle,
        },
        System::{
            SystemServices::FILE_PERSISTENT_ACLS,
            Threading::{CreateMutexW, GetExitCodeProcess, INFINITE, WaitForSingleObject},
        },
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::{
                IDCANCEL, IDOK, MB_DEFBUTTON2, MB_ICONWARNING, MB_OKCANCEL, MessageBoxW,
                SW_SHOWNORMAL,
            },
        },
    },
    core::w,
};

const PACKAGE: &[u8] = include_bytes!("../../third_party/usbpcap/USBPcapSetup.exe");
const HASH: &str = "87a7edf9bbbcf07b5f4373d9a192a6770d2ff3add7aa1e276e82e38582ccb622";
const INVALID: &str = "USBPcap 安装包校验失败。";
pub(super) const START_FAILED: &str = "无法启动 USBPcap 安装程序。";
const CANCELLED: &str = "已取消 USBPcap 安装。";
const BUSY: &str = "USBPcap 安装程序正在运行。";
type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn check_request(label: &str, demo: bool, data: &serde_json::Value) -> Result<()> {
    if label != "main" || demo || !data.as_object().is_some_and(|obj| obj.is_empty()) {
        return Err(START_FAILED);
    }
    Ok(())
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

fn confirmation(locale: &str) -> String {
    let question = translate_builtin(
        locale,
        "要启动由 Tomasz Moń 签名的 USBPcap 安装程序吗？",
        "Start the USBPcap installer signed by Tomasz Moń?",
    );
    let warning = translate_builtin(
        locale,
        "USBPcap 是第三方内核驱动，安装需要管理员权限，可能要重启电脑。",
        "USBPcap is a third-party kernel driver. Installation requires administrator rights and may require a restart.",
    );
    format!("{question}\n\n{warning}")
}

fn single_instance() -> Result<OwnedHandle> {
    // Keep the named object alive from the confirmation through process exit.
    // No ownership or wait is needed, even across separate app instances.
    unsafe {
        let handle = CreateMutexW(null(), 0, w!("Local\\BatteryHub.USBPcap.Setup"));
        let error = GetLastError();
        if handle.is_null() {
            return Err(START_FAILED);
        }
        let guard = OwnedHandle::from_raw_handle(handle);
        if error == ERROR_ALREADY_EXISTS {
            return Err(BUSY);
        }
        Ok(guard)
    }
}

fn private_directory() -> Result<PathBuf> {
    let temp = std::env::temp_dir()
        .canonicalize()
        .map_err(|_| START_FAILED)?;
    // ShellExecute expects an ordinary absolute path. Reject UNC names and
    // volumes where a protected DACL would have no effect.
    let temp = temp.to_str().ok_or(START_FAILED)?;
    let temp = temp.strip_prefix(r"\\?\").unwrap_or(temp);
    let drive = temp
        .get(..3)
        .filter(|s| s.ends_with(":\\") && s.as_bytes()[0].is_ascii_alphabetic())
        .ok_or(START_FAILED)?;
    let root = wide(drive.as_ref());
    let mut flags = 0;
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: root is a terminated drive root, unused outputs are null.
    unsafe {
        if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED
            || GetVolumeInformationW(
                root.as_ptr(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                &mut flags,
                null_mut(),
                0,
            ) == 0
            || flags & FILE_PERSISTENT_ACLS == 0
        {
            return Err(START_FAILED);
        }
    }
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| START_FAILED)?;
    let dir = Path::new(temp).join(format!(
        "BatteryHub-USB-{:032x}",
        u128::from_le_bytes(nonce)
    ));
    let path = wide(dir.as_os_str());
    // Do not inherit the temp root's ACL. Owner and SYSTEM have full access.
    // An administrator supplying credentials for UAC needs read/execute only.
    unsafe {
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)(A;OICI;FRFX;;;BA)"),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(START_FAILED);
        }
        let attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let created = CreateDirectoryW(path.as_ptr(), &attrs);
        LocalFree(sd);
        if created == 0 {
            return Err(START_FAILED);
        }
    }
    Ok(dir)
}

type FileId = (u32, u32, u32);
fn file_id(file: &File) -> Result<FileId> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the borrowed handle and output live through this call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.nNumberOfLinks != 1
    {
        return Err(INVALID);
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

struct Staging {
    dir: PathBuf,
    directory_lock: Option<File>,
    file_id: Option<FileId>,
}

impl Staging {
    fn create() -> Result<Self> {
        let mut stage = Self {
            dir: private_directory()?,
            directory_lock: None,
            file_id: None,
        };
        let lock = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&stage.dir)
            .map_err(|_| START_FAILED)?;
        let meta = lock.metadata().map_err(|_| START_FAILED)?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(INVALID);
        }
        stage.directory_lock = Some(lock);
        Ok(stage)
    }

    fn path(&self) -> PathBuf {
        self.dir.join("USBPcapSetup.exe")
    }

    fn write(&mut self) -> Result<()> {
        let mut writer = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(self.path())
            .map_err(|_| START_FAILED)?;
        self.file_id = Some(file_id(&writer)?);
        writer
            .write_all(PACKAGE)
            .and_then(|_| writer.sync_all())
            .map_err(|_| START_FAILED)
    }

    fn verify_and_lock(&self) -> Result<File> {
        let file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path())
            .map_err(|_| INVALID)?;
        if Some(file_id(&file)?) != self.file_id
            || file.metadata().map_err(|_| INVALID)?.len() != PACKAGE.len() as u64
        {
            return Err(INVALID);
        }
        let mut hash = Sha256::new();
        std::io::copy(&mut &file, &mut hash).map_err(|_| INVALID)?;
        if format!("{:x}", hash.finalize()) != HASH {
            return Err(INVALID);
        }
        Ok(file)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // Delete only the object we created, by handle. Never recursively
        // remove the staging directory or follow a substituted link.
        if let Some(id) = self.file_id
            && let Ok(file) = File::options()
                .access_mode(DELETE | FILE_READ_ATTRIBUTES)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(self.path())
            && file_id(&file) == Ok(id)
        {
            let delete = FILE_DISPOSITION_INFO { DeleteFile: true };
            // SAFETY: file is still open and delete points to a sized struct.
            unsafe {
                SetFileInformationByHandle(
                    file.as_raw_handle(),
                    FileDispositionInfo,
                    std::ptr::from_ref(&delete).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32,
                );
            }
        }
        drop(self.directory_lock.take());
        let _ = fs::remove_dir(&self.dir);
    }
}

fn launch(owner: HWND, stage: &Staging) -> Result<()> {
    let _lock = stage.verify_and_lock()?;
    let path = wide(stage.path().as_os_str());
    let dir = wide(stage.dir.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: w!("runas"),
        lpFile: path.as_ptr(),
        lpDirectory: dir.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: launch uses fixed, terminated strings and no parameters. The
    // process and verified file stay open through the interactive installer.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            .ok()
            .map_err(|_| START_FAILED)?;
        let launched = ShellExecuteExW(&mut info);
        let error = GetLastError();
        CoUninitialize();
        if launched == 0 {
            return Err(if error == ERROR_CANCELLED {
                CANCELLED
            } else {
                START_FAILED
            });
        }
        if info.hProcess.is_null() {
            return Err(START_FAILED);
        }
        let process = OwnedHandle::from_raw_handle(info.hProcess);
        let mut status = 0;
        if WaitForSingleObject(process.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(process.as_raw_handle(), &mut status) == 0
        {
            return Err(START_FAILED);
        }
        match status {
            0 | ERROR_SUCCESS_REBOOT_REQUIRED | ERROR_SUCCESS_REBOOT_INITIATED => Ok(()),
            1 | ERROR_CANCELLED | ERROR_INSTALL_USEREXIT => Err(CANCELLED),
            _ => Err(START_FAILED),
        }
    }
}

pub(super) fn run(owner: HWND, locale: &str) -> Result<()> {
    let _instance = single_instance()?;
    let text = wide(confirmation(locale).as_ref());
    // SAFETY: owner is the calling main webview. Cancel is the default.
    match unsafe {
        MessageBoxW(
            owner,
            text.as_ptr(),
            w!("BatteryHub · USBPcap"),
            MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING,
        )
    } {
        IDOK => {}
        IDCANCEL => return Err(CANCELLED),
        _ => return Err(START_FAILED),
    }
    let mut stage = Staging::create()?;
    stage.write()?;
    launch(owner, &stage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_only_an_empty_request_from_the_live_main_view() {
        assert!(check_request("main", false, &json!({})).is_ok());
        assert_eq!(check_request("main", true, &json!({})), Err(START_FAILED));
        assert_eq!(check_request("hover", false, &json!({})), Err(START_FAILED));
        for args in [
            json!({"path":"other.exe"}),
            json!({"args":["/S"]}),
            json!(null),
        ] {
            assert_eq!(check_request("main", false, &args), Err(START_FAILED));
        }
        for &(locale, _) in batteryhub::localize::builtin_languages() {
            let text = confirmation(locale);
            assert!(text.contains("Tomasz Moń") && text.contains("USBPcap"));
        }
        assert!(confirmation("zh-Hant").contains("核心驅動程式"));
        assert!(confirmation("zh-TW").contains("重新啟動"));
        assert!(confirmation("zh-CN").contains("重启"));
        assert!(confirmation("en").contains("restart"));
        assert!(confirmation("zh-CN").contains("内核驱动"));
        let original = confirmation("en");
        for &(locale, _) in batteryhub::localize::builtin_languages() {
            if locale != "en" {
                let translated = confirmation(locale);
                assert_eq!(translated.lines().count(), 3);
                for (a, b) in translated.split("\n\n").zip(original.split("\n\n")) {
                    assert_ne!(a, b, "{locale}");
                }
            }
        }
    }

    #[test]
    fn single_instance_covers_dialog_and_installer_lifetime() {
        let active = single_instance().unwrap();
        assert_eq!(single_instance().unwrap_err(), BUSY);
        drop(active);
        assert!(single_instance().is_ok());
    }

    #[test]
    fn pinned_package_is_readable_but_locked_until_cleanup() {
        let mut stage = Staging::create().unwrap();
        let dir = stage.dir.clone();
        stage.write().unwrap();
        let lock = stage.verify_and_lock().unwrap();
        assert_eq!(fs::read(stage.path()).unwrap(), PACKAGE);
        assert!(File::options().write(true).open(stage.path()).is_err());
        assert!(fs::rename(stage.path(), dir.join("changed.exe")).is_err());
        drop(lock);
        drop(stage);
        assert!(!dir.exists());
    }

    #[test]
    fn rejects_modified_and_truncated_packages_before_launch() {
        let mut stage = Staging::create().unwrap();
        let dir = stage.dir.clone();
        stage.write().unwrap();
        let mut changed = PACKAGE.to_vec();
        changed[0] ^= 1;
        fs::write(stage.path(), &changed).unwrap();
        assert_eq!(stage.verify_and_lock().unwrap_err(), INVALID);
        fs::write(stage.path(), &changed[..32]).unwrap();
        assert_eq!(stage.verify_and_lock().unwrap_err(), INVALID);
        drop(stage);
        assert!(!dir.exists());
    }

    #[test]
    fn rejects_replacement_even_with_identical_bytes_and_leaves_it_alone() {
        let mut stage = Staging::create().unwrap();
        let dir = stage.dir.clone();
        let original = dir.join("original.bin");
        let replacement = stage.path();
        stage.write().unwrap();
        fs::rename(&replacement, &original).unwrap();
        fs::write(&replacement, PACKAGE).unwrap();
        let rejected = stage.verify_and_lock().unwrap_err();
        drop(stage);
        let both_remain = original.is_file() && replacement.is_file();
        let _ = fs::remove_file(original);
        let _ = fs::remove_file(replacement);
        let _ = fs::remove_dir(dir);
        assert_eq!(rejected, INVALID);
        assert!(both_remain);
    }
}
