#![cfg(windows)]
//! Hosted-only ordinary temporary-root disposal control. No ACL changes.
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
};
fn opened(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}
fn identity(file: &File) -> io::Result<(u32, u32, u32)> {
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    if info.dwFileAttributes & 0x400 != 0 || info.dwFileAttributes & 0x10 == 0 {
        return Err(io::Error::other("type"));
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}
fn control() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.keep(); // Never recurse through a name if custody becomes uncertain.
    println!("WP0_PHASE=root-created");
    let held = opened(&path, FILE_GENERIC_READ | DELETE)?;
    let id = identity(&held)?;
    println!("WP0_PHASE=handle-identified");
    let named = opened(&path, FILE_GENERIC_READ)?;
    if identity(&named)? != id {
        return Err(io::Error::other("identity"));
    }
    drop(named);
    println!("WP0_PHASE=name-matched");
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            held.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    println!("WP0_PHASE=disposition-set");
    drop(held);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err(io::Error::other("absence")),
    }
    println!("WP0_PHASE=absence-verified");
    Ok(())
}
#[test]
fn ordinary_temp_root_disposal() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    if let Err(e) = control() {
        let category = match e.raw_os_error() {
            Some(5) => "access-denied",
            Some(32) => "sharing-violation",
            _ => "other",
        };
        println!("WP0_FAILURE={category}");
        panic!("WP0_CONTROL_FAILED");
    }
    println!("WP0_RESULT=passed");
}
