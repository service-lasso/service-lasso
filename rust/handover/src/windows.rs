//! Windows-only disposable reference-protocol peer, never a PID/workspace selector.
#[path = "windows_private.rs"]
mod private;
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FileDispositionInfo,
        GetFileInformationByHandle, SetFileInformationByHandle,
    },
    System::{
        Environment::GetCommandLineW,
        LibraryLoader::GetModuleFileNameW,
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};
const STATE: &str = ".service-lasso";
const LOCK: &str = "workspace-lifecycle.lock";
fn open(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?)
}
fn info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
    let mut information = unsafe { std::mem::zeroed() };
    ensure!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) } != 0,
        "file identity unavailable: {}",
        std::io::Error::last_os_error()
    );
    ensure!(
        information.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "redirected object"
    );
    Ok(information)
}
fn same(a: &File, b: &File) -> Result<bool> {
    let a = info(a)?;
    let b = info(b)?;
    Ok((a.dwVolumeSerialNumber, a.nFileIndexHigh, a.nFileIndexLow)
        == (b.dwVolumeSerialNumber, b.nFileIndexHigh, b.nFileIndexLow))
}
// JavaScript /\s/ includes BOM but excludes Unicode NEXT LINE (U+0085).
fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}
fn identity() -> Result<serde_json::Value> {
    unsafe {
        let mut created: FILETIME = std::mem::zeroed();
        let mut exit: FILETIME = std::mem::zeroed();
        let mut kernel: FILETIME = std::mem::zeroed();
        let mut user: FILETIME = std::mem::zeroed();
        ensure!(
            GetProcessTimes(
                GetCurrentProcess(),
                &mut created,
                &mut exit,
                &mut kernel,
                &mut user
            ) != 0,
            "process creation time unavailable"
        );
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        let ms = ticks
            .checked_div(10_000)
            .and_then(|x| x.checked_sub(11_644_473_600_000))
            .context("invalid process creation time")?;
        let created = DateTime::<Utc>::from_timestamp_millis(i64::try_from(ms)?)
            .context("invalid process creation time")?;
        let mut executable = vec![0; 32768];
        let len = GetModuleFileNameW(
            std::ptr::null_mut(),
            executable.as_mut_ptr(),
            executable.len() as u32,
        ) as usize;
        ensure!(
            len > 0 && len < executable.len(),
            "executable identity unavailable"
        );
        let executable = String::from_utf16(&executable[..len])?;
        let command = GetCommandLineW();
        ensure!(!command.is_null(), "command identity unavailable");
        let mut len = 0;
        while len < 32768 && *command.add(len) != 0 {
            len += 1;
        }
        ensure!(len > 0 && len < 32768, "command identity unavailable");
        let command = String::from_utf16(std::slice::from_raw_parts(command, len))?;
        let command = command
            .split(js_space)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        ensure!(!command.is_empty(), "command identity unavailable");
        Ok(
            json!({"pid":std::process::id(), "createdAt":created.to_rfc3339_opts(SecondsFormat::Millis,true),
            "executablePath":executable,"commandHash":format!("{:x}",Sha256::digest(command.as_bytes()))}),
        )
    }
}
/// Only creates a fresh private disposable workspace; no existing-path input.
pub struct Rehearsal {
    path: PathBuf,
    root: File,
    state: File,
    held: Option<(File, Vec<u8>)>,
}
impl Rehearsal {
    pub fn create() -> Result<Self> {
        let parent_path = std::env::temp_dir();
        let parent = open(&parent_path)?;
        info(&parent)?;
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("entropy unavailable"))?;
        let name = format!("lasso-handover-{:032x}", u128::from_be_bytes(random));
        let root = private::create(&parent, name.as_ref(), true)?;
        let state = private::create(&root, STATE.as_ref(), true)?;
        let rehearsal = Self {
            path: parent_path.join(name),
            root,
            state,
            held: None,
        };
        rehearsal.verify()?;
        Ok(rehearsal)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    fn verify(&self) -> Result<()> {
        private::validate(&self.root)?;
        private::validate(&self.state)?;
        ensure!(
            same(&open(&self.path)?, &self.root)?
                && same(&open(&self.path.join(STATE))?, &self.state)?,
            "workspace replaced"
        );
        Ok(())
    }
    pub fn acquire(&mut self) -> Result<()> {
        ensure!(self.held.is_none(), "already held");
        self.verify()?;
        self.acquire_identity(identity())
    }
    fn acquire_identity(&mut self, identity: Result<serde_json::Value>) -> Result<()> {
        // Gather complete identity before creating any owner record.
        let identity = identity?;
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("entropy unavailable"))?;
        let bytes = serde_json::to_vec(&json!({"version":1,
            "token":format!("{:032x}",u128::from_be_bytes(random)), "pid":std::process::id(),
            "identity":identity,"acquiredAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true)}))?;
        let mut file = private::create(&self.state, LOCK.as_ref(), false)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        self.held = Some((file, bytes));
        self.check()
    }
    pub fn check(&self) -> Result<()> {
        self.verify()?;
        let (held, bytes) = self.held.as_ref().context("no lock")?;
        let current = open(&self.path.join(STATE).join(LOCK))?;
        private::validate(&current)?;
        ensure!(
            same(held, &current)? && info(&current)?.nNumberOfLinks == 1,
            "lock replaced"
        );
        let mut observed = Vec::new();
        current
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut observed)?;
        ensure!(&observed == bytes, "owner record changed");
        Ok(())
    }
    pub fn release(&mut self) -> Result<()> {
        self.check()?;
        let (held, _) = self.held.as_ref().context("no lock")?;
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // Delete the verified held object, never a subsequently replaced pathname.
        ensure!(
            unsafe {
                SetFileInformationByHandle(
                    held.as_raw_handle(),
                    FileDispositionInfo,
                    (&disposition as *const FILE_DISPOSITION_INFO).cast(),
                    std::mem::size_of_val(&disposition) as u32,
                )
            } != 0,
            "release failed: {}",
            std::io::Error::last_os_error()
        );
        self.held = None;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn unavailable_identity_cannot_publish_a_lock() {
        let mut r = Rehearsal::create().unwrap();
        assert!(
            r.acquire_identity(Err(anyhow::anyhow!("identity unavailable")))
                .is_err()
        );
        assert!(!r.path.join(STATE).join(LOCK).exists());
        let path = r.path.clone();
        drop(r);
        fs::remove_dir(path.join(STATE)).unwrap();
        fs::remove_dir(path).unwrap();
    }
    #[test]
    fn changed_and_replaced_lock_are_preserved() {
        let mut r = Rehearsal::create().unwrap();
        r.acquire().unwrap();
        assert!(r.acquire().is_err());
        let lock = r.path.join(STATE).join(LOCK);
        let saved = r.path.join(STATE).join("saved");
        fs::rename(&lock, &saved).unwrap();
        // std reads share write/delete; avoid CopyFile platform sharing policy.
        fs::write(&lock, fs::read(&saved).unwrap()).unwrap();
        assert!(r.release().is_err());
        assert_eq!(fs::read(&lock).unwrap(), fs::read(&saved).unwrap());
        fs::remove_file(&lock).unwrap();
        fs::rename(&saved, &lock).unwrap();
        fs::write(&lock, "changed").unwrap();
        assert!(r.release().is_err());
        assert_eq!(fs::read_to_string(&lock).unwrap(), "changed");
        let path = r.path.clone();
        drop(r);
        fs::remove_file(lock).unwrap();
        fs::remove_dir(path.join(STATE)).unwrap();
        fs::remove_dir(path).unwrap();
    }
    #[test]
    fn pinned_directories_and_hardlinked_lock_refuse_mutation() {
        let mut r = Rehearsal::create().unwrap();
        let state = r.path.join(STATE);
        assert!(fs::rename(&state, r.path.join("redirected")).is_err());
        r.acquire().unwrap();
        let lock = state.join(LOCK);
        let alias = state.join("alias");
        fs::hard_link(&lock, &alias).unwrap();
        assert!(r.release().is_err());
        assert!(lock.exists() && alias.exists());
        fs::remove_file(alias).unwrap();
        r.release().unwrap();
        let path = r.path.clone();
        drop(r);
        fs::remove_dir(state).unwrap();
        fs::remove_dir(path).unwrap();
    }
    #[test]
    fn existing_record_is_never_reclaimed_by_native() {
        let mut r = Rehearsal::create().unwrap();
        let lock = r.path.join(STATE).join(LOCK);
        fs::write(&lock, "stale or unknown owner").unwrap();
        assert!(r.acquire().is_err());
        assert_eq!(fs::read_to_string(&lock).unwrap(), "stale or unknown owner");
        let path = r.path.clone();
        drop(r);
        fs::remove_file(lock).unwrap();
        fs::remove_dir(path.join(STATE)).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
