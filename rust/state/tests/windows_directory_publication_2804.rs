#![cfg(windows)]
//! Generated-only nonempty directory no-replace observation; no crash claim.
use std::{fs::{self, File, OpenOptions}, io::{self, Read}, os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle}, path::Path, ptr};
use windows_sys::{Wdk::Storage::FileSystem::{FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile}, Win32::{Foundation::RtlNtStatusToDosError, Security::{DACL_SECURITY_INFORMATION, GetKernelObjectSecurity}, Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle}, System::IO::IO_STATUS_BLOCK}};
const SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
fn dir(path: &Path, access: u32) -> io::Result<File> {
    let file = OpenOptions::new().access_mode(access).share_mode(SHARE).custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    id(&file, true)?; Ok(file)
}
fn info(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut value = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), value.as_mut_ptr()) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { value.assume_init() })
}
fn id(file: &File, directory: bool) -> io::Result<(u32, u32, u32)> {
    let value = info(file)?;
    if value.dwFileAttributes & 0x400 != 0 || (value.dwFileAttributes & 0x10 != 0) != directory
        || (value.nFileIndexHigh == 0 && value.nFileIndexLow == 0) || (!directory && value.nNumberOfLinks != 1) {
        return Err(io::Error::other("identity"));
    }
    Ok((value.dwVolumeSerialNumber, value.nFileIndexHigh, value.nFileIndexLow))
}
fn same(path: &Path, held: &File) -> io::Result<()> {
    if id(&dir(path, FILE_GENERIC_READ)?, true)? != id(held, true)? { return Err(io::Error::other("identity")); }
    Ok(())
}
fn security(file: &File) -> io::Result<Vec<u8>> {
    let mut needed = 0;
    unsafe { GetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, ptr::null_mut(), 0, &mut needed); }
    if needed == 0 || needed > 65536 { return Err(io::Error::other("security")); }
    let mut storage = vec![0u32; (needed as usize).div_ceil(4)];
    if unsafe { GetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, storage.as_mut_ptr().cast(), needed, &mut needed) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if needed as usize > storage.len() * 4 { return Err(io::Error::other("security")); }
    let bytes = unsafe { std::slice::from_raw_parts(storage.as_ptr().cast::<u8>(), needed as usize) };
    Ok(bytes.to_vec())
}
fn names(path: &Path, expected: &[&str]) -> io::Result<()> {
    let mut actual = fs::read_dir(path)?.map(|v| v.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?; actual.sort();
    let mut expected = expected.iter().map(std::ffi::OsString::from).collect::<Vec<_>>(); expected.sort();
    if actual != expected { return Err(io::Error::other("namespace")); } Ok(())
}
fn payload(path: &Path, expected: &[u8]) -> io::Result<(u32, u32, u32)> {
    let file = OpenOptions::new().access_mode(FILE_GENERIC_READ).share_mode(SHARE).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let value = id(&file, false)?;
    let mut data = Vec::new(); file.take(1025).read_to_end(&mut data)?;
    if data != expected { return Err(io::Error::other("content")); }
    Ok(value)
}
fn publish(source: &File, dest: &File, name: &str) -> io::Result<()> {
    let utf16 = std::ffi::OsStr::new(name).encode_wide().collect::<Vec<_>>();
    if utf16.is_empty() || name.contains(['/', '\\', ':']) { return Err(io::Error::other("name")); }
    let needed = std::mem::size_of::<FILE_RENAME_INFO>() + utf16.len() * 2;
    if std::mem::size_of::<FILE_RENAME_INFO>() != std::mem::size_of::<FILE_RENAME_INFORMATION>()
        || std::mem::offset_of!(FILE_RENAME_INFO, FileName) != std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName)
        || std::mem::offset_of!(FILE_RENAME_INFO, RootDirectory) != std::mem::offset_of!(FILE_RENAME_INFORMATION, RootDirectory)
        || std::mem::offset_of!(FILE_RENAME_INFO, FileNameLength) != std::mem::offset_of!(FILE_RENAME_INFORMATION, FileNameLength) { return Err(io::Error::other("layout")); }
    let mut buffer = vec![0u64; needed.div_ceil(8)];
    let row = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe {
        (*row).Anonymous.ReplaceIfExists = false; (*row).RootDirectory = dest.as_raw_handle(); (*row).FileNameLength = (utf16.len() * 2) as u32;
        ptr::copy_nonoverlapping(utf16.as_ptr(), ptr::addr_of_mut!((*row).FileName).cast::<u16>(), utf16.len());
        let mut iosb: IO_STATUS_BLOCK = std::mem::zeroed();
        let status = NtSetInformationFile(source.as_raw_handle(), &mut iosb, row.cast(), needed as u32, FileRenameInformation);
        if status != 0 { return Err(io::Error::from_raw_os_error(RtlNtStatusToDosError(status) as i32)); }
    }
    Ok(())
}
fn absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) { Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()), _ => Err(io::Error::other("present")) }
}

#[test]
fn generated_nonempty_directory_publication() -> io::Result<()> {
    let root = tempfile::tempdir()?.keep(); // retained until ephemeral runner teardown
    let source_parent = root.join("source-parent"); let dest_parent = root.join("dest-parent");
    fs::create_dir(&source_parent)?; fs::create_dir(&dest_parent)?;
    let retained = source_parent.join("collision"); let candidate = source_parent.join("candidate");
    let target = dest_parent.join("occupied"); let published = dest_parent.join("published");
    for child in [&retained, &candidate, &target] { fs::create_dir(child)?; }
    fs::write(retained.join("payload"), b"collision")?;
    fs::write(candidate.join("payload"), b"candidate")?;
    fs::write(target.join("payload"), b"target")?;
    let root_handle = dir(&root, FILE_GENERIC_READ)?; let source_handle = dir(&source_parent, FILE_GENERIC_READ | FILE_GENERIC_WRITE)?;
    let dest_handle = dir(&dest_parent, FILE_GENERIC_READ | FILE_GENERIC_WRITE)?;
    let collision_handle = dir(&retained, FILE_GENERIC_READ | DELETE)?;
    let candidate_handle = dir(&candidate, FILE_GENERIC_READ | DELETE)?; let target_handle = dir(&target, FILE_GENERIC_READ)?;
    let device = id(&source_handle, true)?.0;
    if [id(&root_handle, true)?.0, id(&dest_handle, true)?.0, id(&candidate_handle, true)?.0,
        id(&collision_handle, true)?.0, id(&target_handle, true)?.0].iter().any(|value| *value != device) {
        return Err(io::Error::other("volume"));
    }
    same(&root, &root_handle)?; same(&source_parent, &source_handle)?; same(&dest_parent, &dest_handle)?;
    same(&retained, &collision_handle)?; same(&candidate, &candidate_handle)?; same(&target, &target_handle)?;
    names(&source_parent, &["candidate", "collision"])?; names(&dest_parent, &["occupied"])?;
    for child in [&retained, &candidate, &target] { names(child, &["payload"])?; }
    let collision_file = payload(&retained.join("payload"), b"collision")?;
    let candidate_file = payload(&candidate.join("payload"), b"candidate")?;
    let target_file = payload(&target.join("payload"), b"target")?;
    let security_before = [security(&root_handle)?, security(&source_handle)?, security(&dest_handle)?,
        security(&collision_handle)?, security(&candidate_handle)?, security(&target_handle)?];
    match publish(&collision_handle, &dest_handle, "occupied") {
        Err(error) if matches!(error.raw_os_error(), Some(80 | 183)) => (),
        _ => return Err(io::Error::other("collision")),
    }
    same(&retained, &collision_handle)?; same(&target, &target_handle)?;
    if payload(&retained.join("payload"), b"collision")? != collision_file
        || payload(&target.join("payload"), b"target")? != target_file { return Err(io::Error::other("changed")); }
    names(&source_parent, &["candidate", "collision"])?; names(&dest_parent, &["occupied"])?;
    publish(&candidate_handle, &dest_handle, "published")?;
    absent(&candidate)?; same(&published, &candidate_handle)?;
    same(&root, &root_handle)?; same(&source_parent, &source_handle)?; same(&dest_parent, &dest_handle)?;
    same(&retained, &collision_handle)?; same(&target, &target_handle)?;
    names(&root, &["dest-parent", "source-parent"])?; names(&source_parent, &["collision"])?;
    names(&dest_parent, &["occupied", "published"])?;
    for child in [&retained, &published, &target] { names(child, &["payload"])?; }
    if payload(&retained.join("payload"), b"collision")? != collision_file
        || payload(&published.join("payload"), b"candidate")? != candidate_file
        || payload(&target.join("payload"), b"target")? != target_file
        || security_before != [security(&root_handle)?, security(&source_handle)?, security(&dest_handle)?,
            security(&collision_handle)?, security(&candidate_handle)?, security(&target_handle)?] {
        return Err(io::Error::other("changed"));
    }
    println!("\nDIRECTORY_PUBLICATION=observed;interruption=unavailable;fixture=retained");
    Ok(())
}
