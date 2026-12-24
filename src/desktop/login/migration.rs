//! The installer stages an entire new copy first. A registry transaction
//! publishes the new ARP entry and retires the old Run value together.
//! The running old application and its user data stay untouched until commit.
use super::*;
use crate::desktop::platform::autostart::{migration_locked, same_path, shortcut_target};
use std::{fs, process};
use windows::{
    Win32::{
        System::Com::IPersistFile,
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, ShellLink,
        },
    },
    core::{GUID, HSTRING},
};
use windows_sys::Win32::Storage::FileSystem::{GetLongPathNameW, GetShortPathNameW};
use winreg::{RegKey, enums::*, transaction::Transaction};

const ARP: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BatteryHub";
const OLD: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BatteryHubRust";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn folder(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: the shell returns a task-allocated string for this user.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let value = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(value.map_err(io::Error::other)?))
    }
}

fn regular(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Ok(m) if m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => Ok(true),
        Ok(_) => Err(denied()),
        Err(e) => Err(e),
    }
}
fn value(key: &RegKey, name: &str) -> io::Result<Option<String>> {
    match key.get_value(name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        v => v.map(Some),
    }
}
struct Plan {
    old: PathBuf,
    new: PathBuf,
    legacy: bool,
    run: Option<&'static str>,
}
fn plan(tx: &Transaction) -> io::Result<Plan> {
    if !elevation::is_admin() || task(Action::Status)? != "off" {
        return Err(denied());
    }
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let (entry, legacy) = match root.open_subkey_transacted(ARP, tx) {
        Ok(entry) => (entry, false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            (root.open_subkey_transacted(OLD, tx)?, true)
        }
        Err(e) => return Err(e),
    };
    let programs = folder(&FOLDERID_LocalAppData)?.join("Programs");
    let old = programs.join(if legacy {
        "BatteryHub-Rust"
    } else {
        "BatteryHub"
    });
    let uninstaller = old.join(if legacy {
        "Uninstall-BatteryHub-Rust.exe"
    } else {
        "Uninstall-BatteryHub.exe"
    });
    let old_exe = old.join("BatteryHub.exe");
    if !same_path(
        &entry.get_value::<String, _>("InstallLocation")?,
        &old.to_string_lossy(),
    ) || (!legacy && entry.get_value::<String, _>("Publisher")? != "BigTiger")
        || !same_path(
            &entry.get_value::<String, _>("UninstallString")?,
            &format!("\"{}\"", uninstaller.display()),
        )
        || !regular(&old_exe)?
        || !regular(&uninstaller)?
        || old.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || programs.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(denied());
    }
    let base = program_files()?;
    let new = target(&base, &batteryhub::account::user_sid()?);
    for parent in new.ancestors().skip(1).take_while(|p| *p != base) {
        if parent.try_exists()? {
            protected(parent)?
        }
    }
    let mut run = None;
    match root.open_subkey_transacted(RUN, tx) {
        Ok(key) => {
            for name in ["BatteryHub", "BatteryHubRust"] {
                if let Some(cmd) = value(&key, name)? {
                    if run.is_some()
                        || !cmd.eq_ignore_ascii_case(&format!("\"{}\" --tray", old_exe.display()))
                    {
                        return Err(denied());
                    }
                    run = Some(name);
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if migration_locked(&old_exe.to_string_lossy(), &new.to_string_lossy()) {
        return Err(denied());
    }
    Ok(Plan {
        old: old_exe,
        new,
        legacy,
        run,
    })
}

pub(super) fn eligible() -> io::Result<()> {
    let p = plan(&Transaction::new()?)?;
    if p.new.parent().ok_or_else(denied)?.try_exists()? {
        return Err(denied());
    }
    Ok(())
}

// Explorer may expand the 8.3 components of a shortcut target. Ask
// Windows for aliases of our known file only. Never resolve, execute or
// follow an arbitrary target supplied by a shortcut.
fn alias(path: &Path, short: bool) -> Option<String> {
    let path = HSTRING::from(path.as_os_str());
    let mut buf = vec![0u16; 32768];
    // SAFETY: the input is NUL terminated and the capacity is in WCHARs.
    let n = unsafe {
        if short {
            GetShortPathNameW(path.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        } else {
            GetLongPathNameW(path.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        }
    } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    String::from_utf16(&buf[..n]).ok()
}

fn same_target(actual: &str, expected: &Path) -> bool {
    if same_path(actual, &expected.to_string_lossy()) {
        return true;
    }
    let Some(long) = alias(expected, false) else {
        return false;
    };
    if same_path(actual, &long) {
        return true;
    }
    let Some(short) = alias(expected, true) else {
        return false;
    };
    // A short profile directory can coexist with a long file name. Match
    // each component against its two OS-provided spellings, with no globbing.
    let mut full = long.split('\\');
    let mut dos = short.split('\\');
    for part in actual.trim_start_matches(r"\\?\").split('\\') {
        let (Some(a), Some(b)) = (full.next(), dos.next()) else {
            return false;
        };
        if !same_path(part, a) && !same_path(part, b) {
            return false;
        }
    }
    full.next().is_none() && dos.next().is_none()
}

// Keep each original in the same directory until the final registry commit.
// An unrelated or broken shortcut is never overwritten.
struct Link {
    path: PathBuf,
    backup: Option<PathBuf>,
    created: bool,
    committed: bool,
}
impl Link {
    fn replace(path: PathBuf, old: &Path, target: Option<&Path>) -> io::Result<Self> {
        let mut link = Self {
            path,
            backup: None,
            created: false,
            committed: false,
        };
        if regular(&link.path)? {
            let current = shortcut_target(&link.path).ok_or_else(denied)?;
            if !same_target(&current, old) {
                return Err(denied());
            }
            let backup = link.path.with_extension(format!("{}.bak", process::id()));
            if backup.try_exists()? {
                return Err(denied());
            }
            fs::rename(&link.path, &backup)?;
            link.backup = Some(backup);
        }
        if let Some(exe) = target {
            fs::create_dir_all(link.path.parent().ok_or_else(denied)?)?;
            // SAFETY: the apartment is initialized for apply, and persists
            // only this fixed executable with no arguments or shell commands.
            unsafe {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell.SetPath(&HSTRING::from(exe.as_os_str()))?;
                shell.SetWorkingDirectory(&HSTRING::from(
                    exe.parent().ok_or_else(denied)?.as_os_str(),
                ))?;
                let file: IPersistFile = shell.cast()?;
                link.created = true;
                file.Save(&HSTRING::from(link.path.as_os_str()), true)?;
            }
            if !same_target(&shortcut_target(&link.path).ok_or_else(denied)?, exe) {
                return Err(denied());
            }
        }
        Ok(link)
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        if !self.committed && self.created {
            let _ = fs::remove_file(&self.path);
        }
        if let Some(old) = &self.backup {
            if self.committed {
                let _ = fs::remove_file(old);
            } else {
                let _ = fs::rename(old, &self.path);
            }
        }
    }
}
struct NewTask(bool);
impl Drop for NewTask {
    fn drop(&mut self) {
        if self.0 {
            let _ = task(Action::Remove);
        }
    }
}

// Content allowlist for the last releases that wrote README.md into
// LocalAppData. Normalize Git's checkout line endings. A changed document
// (including a user edit) must stay where its owner left it.
fn bundled_readme(text: &str) -> bool {
    use sha2::{Digest, Sha256};
    const DIGESTS: &[&str] = &[
        "0fb1531763ac8b9c37483261805154d73438ce44baf8ca0f5679420350bf2d00", // 0.6.1
        "8588df61a60e6ffe1b7e1ef7ba4340986b0d6c85c50e35eb2d20b78cdd0f2206", // 0.6.3
        "3de77adda8c2f8f8de712e4d8fc8e194160fef2ca3aa155a7fe6de893435e644", // 0.6.4, 0.6.5
        "88fde12a2563761bdf01d80e1fdc1b427389e64efbd532931a7659214f3019c4", // 0.6.6
        "8cf8956835515ef750f5272ca28bc3191bea77c5847e40089c9a3fa428414fa0", // 0.6.7
        "5f50b0fddd4f533591b3701b20edc6848b6f61abbe2a52b21a9b3e27a698f39a", // 1.0.0
    ];
    let digest = format!(
        "{:x}",
        Sha256::digest(text.replace("\r\n", "\n").as_bytes())
    );
    DIGESTS.contains(&digest.as_str())
}

fn retire_extras(old: &Path, dir: &Path) {
    for name in [
        "README.md",
        "LICENSE",
        "USBPcap-source.zip",
        "USBPcap-NOTICE.txt",
    ] {
        let previous = old.join(name);
        let installed = dir.join(name);
        if !regular(&previous).unwrap_or(false)
            || !regular(&installed).unwrap_or(false)
            || !fs::metadata(&previous).is_ok_and(|m| m.len() <= 1024 * 1024)
        {
            continue;
        }
        let Ok(data) = fs::read(&previous) else {
            continue;
        };
        if fs::read(installed).is_ok_and(|current| current == data)
            || (name == "README.md" && std::str::from_utf8(&data).is_ok_and(bundled_readme))
        {
            let _ = fs::remove_file(&previous);
        }
    }
}

fn switch(
    tx: Transaction,
    p: Plan,
    desktop: bool,
    menu: bool,
    login: bool,
    size: u32,
) -> io::Result<()> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let dir = p.new.parent().ok_or_else(denied)?;
    let uninstall = dir.join("Uninstall-BatteryHub.exe");
    if !regular(&uninstall)? {
        return Err(denied());
    }
    protected(&p.new)?;
    protected(&uninstall)?;
    let (key, _) = root.create_subkey_transacted(ARP, &tx)?;
    key.set_value("DisplayName", &"BatteryHub")?;
    key.set_value("Publisher", &"BigTiger")?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    key.set_value("InstallLocation", &dir.as_os_str())?;
    key.set_value("DisplayIcon", &format!("\"{}\",0", p.new.display()))?;
    key.set_value("UninstallString", &format!("\"{}\"", uninstall.display()))?;
    key.set_value(
        "QuietUninstallString",
        &format!("\"{}\" /S", uninstall.display()),
    )?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    key.set_value("EstimatedSize", &size)?;
    key.set_value(
        "URLInfoAbout",
        &"https://github.com/BigTiger12688/BatteryHub",
    )?;
    key.set_value(
        "HelpLink",
        &"https://github.com/BigTiger12688/BatteryHub/issues",
    )?;
    drop(key);
    if p.legacy {
        root.delete_subkey_transacted(OLD, &tx)?;
    }
    if let Some(name) = p.run {
        root.open_subkey_transacted_with_flags(RUN, &tx, KEY_SET_VALUE)?
            .delete_value(name)?;
    }
    let mut created = NewTask(false);
    if login {
        task(Action::Create)?;
        created.0 = true;
        if task(Action::Status)? != "on" {
            return Err(denied());
        }
    }
    let mut links = Vec::new();
    for (id, wanted) in [(&FOLDERID_Desktop, desktop), (&FOLDERID_Programs, menu)] {
        let dir = folder(id)?;
        links.push(Link::replace(
            dir.join("BatteryHub.lnk"),
            &p.old,
            wanted.then_some(p.new.as_path()),
        )?);
        if p.legacy && id == &FOLDERID_Programs {
            links.push(Link::replace(
                dir.join("BatteryHub (Rust).lnk"),
                &p.old,
                None,
            )?);
        }
    }
    tx.commit()?;
    created.0 = false;
    for link in &mut links {
        link.committed = true;
    }
    if let Some(old) = p.old.parent() {
        retire_extras(old, dir)
    }
    Ok(())
}

pub(super) fn apply(args: &str) -> io::Result<()> {
    let (flags, size) = args.split_once(',').ok_or_else(denied)?;
    if flags.len() != 3 || !flags.bytes().all(|v| matches!(v, b'0' | b'1')) || !installed()? {
        return Err(denied());
    }
    let size = size.parse::<u32>().map_err(|_| denied())?;
    batteryhub::library_files::verify()?;
    let tx = Transaction::new()?;
    let p = plan(&tx)?;
    let enabled = |i: usize| flags.as_bytes()[i] == b'1';
    // SAFETY: this command runs before WebView startup on a fresh thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? }
    let result = switch(tx, p, enabled(0), enabled(1), enabled(2), size);
    unsafe { CoUninitialize() }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_path_and_malformed_options_cannot_start_migration() {
        for flags in ["", "111", "112,900", "1100,1", "011,abc", "111,1"] {
            assert!(apply(flags).is_err());
        }
    }

    #[test]
    fn failed_link_change_restores_original_and_removes_new_link() {
        let dir = env::temp_dir().join(format!("BatteryHub-links-{}", process::id()));
        fs::create_dir(&dir).unwrap();
        let link = dir.join("BatteryHub.lnk");
        let exe = env::current_exe().unwrap();
        let other = dir.join("Moved application with spaces.exe");
        fs::write(&other, b"sample").unwrap();
        // SAFETY: the test thread has its own apartment.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() }
        drop(Link::replace(link.clone(), &exe, Some(&exe)).unwrap());
        assert!(!link.exists());
        let mut fixture = Link::replace(link.clone(), &exe, Some(&exe)).unwrap();
        fixture.committed = true;
        drop(fixture);
        let before = fs::read(&link).unwrap();
        assert!(Link::replace(link.clone(), &other, None).is_err());
        // Exercise the same spelling mismatch as Windows runners whose
        // temporary directory includes an 8.3 username (where supported).
        let short = alias(&other, true)
            .map(PathBuf::from)
            .unwrap_or_else(|| other.clone());
        assert!(same_target(&other.to_string_lossy(), &short));
        assert!(!same_target(&exe.to_string_lossy(), &short));
        drop(Link::replace(link.clone(), &exe, Some(&short)).unwrap());
        assert_eq!(fs::read(&link).unwrap(), before);
        fs::remove_file(link).unwrap();
        fs::remove_file(other).unwrap();
        fs::remove_dir(dir).unwrap();
        unsafe { CoUninitialize() }
    }

    #[test]
    fn only_unchanged_packaged_extras_are_removed() {
        let root = env::temp_dir().join(format!("BatteryHub-docs-{}", process::id()));
        let new = root.join("new");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&new).unwrap();
        for dir in [&root, &new] {
            fs::write(dir.join("LICENSE"), b"identical").unwrap();
            fs::write(dir.join("README.md"), b"stock").unwrap();
        }
        fs::write(root.join("README.md"), b"personal notes").unwrap();
        retire_extras(&root, &new);
        assert!(!root.join("LICENSE").exists());
        assert_eq!(fs::read(root.join("README.md")).unwrap(), b"personal notes");
        for file in [
            root.join("README.md"),
            new.join("README.md"),
            new.join("LICENSE"),
        ] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(new).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
