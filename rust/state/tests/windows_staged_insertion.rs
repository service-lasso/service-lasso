#![cfg(windows)]
//! Generated hosted-only held-relative rename comparison; no image or process.
use std::{
    fs::{File, OpenOptions},
    io,
    io::{Read, Seek, SeekFrom, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT,
            FILE_RENAME_INFORMATION, FILE_SYNCHRONOUS_IO_NONALERT, FileRenameInformation,
            NtCreateFile, NtSetInformationFile,
        },
    },
    Win32::{
        Foundation::{LocalFree, RtlNtStatusToDosError, UNICODE_STRING},
        Security::{
            ACCESS_ALLOWED_ACE, ACL,
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
            GetKernelObjectSecurity, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
            SE_DACL_PROTECTED, WinCreatorOwnerRightsSid,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_INFO,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
            FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_RENAME_INFO, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, FileRenameInfo,
            GetFileInformationByHandle, GetVolumeInformationByHandleW, SetFileInformationByHandle,
            WRITE_DAC,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};
const ALL_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const DELETE_CHILD: u32 = 0x40;
struct Descriptor(*mut core::ffi::c_void);
impl Descriptor {
    fn new(sddl: &str) -> io::Result<Self> {
        let wide: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut value = ptr::null_mut();
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                1,
                &mut value,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(value))
    }
}
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}
fn create(parent: &File, selected_name: &str, sd: &Descriptor) -> io::Result<File> {
    let mut name: Vec<u16> = std::ffi::OsStr::new(selected_name).encode_wide().collect();
    let size = (name.len() * 2) as u16;
    let mut unicode = UNICODE_STRING {
        Length: size,
        MaximumLength: size,
        Buffer: name.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &mut unicode,
        Attributes: 0x40,
        SecurityDescriptor: sd.0.cast(),
        SecurityQualityOfService: ptr::null_mut(),
    };
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    let mut handle = ptr::null_mut();
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE | WRITE_DAC | DELETE_CHILD,
            &attributes,
            &mut status_block,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            ALL_SHARE,
            FILE_CREATE,
            FILE_OPEN_REPARSE_POINT | FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT,
            ptr::null(),
            0,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}
fn info(file: &File) -> io::Result<(u32, u32, u32)> {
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
fn open_dir(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(ALL_SHARE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}
struct Captured {
    words: Vec<u32>,
    len: usize,
}
impl Captured {
    fn read(file: &File) -> io::Result<Self> {
        let mut needed = 0;
        unsafe {
            GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                0,
                &mut needed,
            );
        }
        if needed == 0 || needed > 65536 {
            return Err(io::Error::other("descriptor-size"));
        }
        let mut words = vec![0u32; (needed as usize + 3) / 4];
        if unsafe {
            GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                words.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if needed as usize > words.len() * std::mem::size_of::<u32>() {
            return Err(io::Error::other("descriptor-size"));
        }
        Ok(Self {
            words,
            len: needed as usize,
        })
    }
}
fn restrictive_child(file: &File, add_file: bool) -> io::Result<()> {
    let mut flags = 0u32;
    if unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut flags,
            ptr::null_mut(),
            0,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    const FILE_PERSISTENT_ACLS: u32 = 0x8;
    if flags & FILE_PERSISTENT_ACLS == 0 {
        return Err(io::Error::other("persistent-acl-unavailable"));
    }
    let mut descriptor = Captured::read(file)?;
    let mut control = 0u16;
    let mut revision = 0u32;
    if unsafe {
        GetSecurityDescriptorControl(
            descriptor.words.as_mut_ptr().cast(),
            &mut control,
            &mut revision,
        )
    } == 0
        || control & SE_DACL_PROTECTED == 0
    {
        return Err(io::Error::other("unprotected-dacl"));
    }
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = ptr::null_mut();
    if unsafe {
        GetSecurityDescriptorDacl(
            descriptor.words.as_mut_ptr().cast(),
            &mut present,
            &mut dacl,
            &mut defaulted,
        )
    } == 0
        || present == 0
        || dacl.is_null()
    {
        return Err(io::Error::other("unexpected-dacl"));
    }
    let start = descriptor.words.as_ptr() as usize;
    let end = start
        .checked_add(descriptor.len)
        .ok_or_else(|| io::Error::other("descriptor-bounds"))?;
    let acl_address = dacl as usize;
    if acl_address < start
        || acl_address
            .checked_add(std::mem::size_of::<ACL>())
            .is_none_or(|v| v > end)
    {
        return Err(io::Error::other("acl-bounds"));
    }
    let acl = unsafe { &*dacl };
    if acl.AceCount != 1
        || (acl.AclSize as usize) < std::mem::size_of::<ACL>()
        || acl_address
            .checked_add(acl.AclSize as usize)
            .is_none_or(|v| v > end)
    {
        return Err(io::Error::other("unexpected-dacl"));
    }
    let mut ace = ptr::null_mut();
    if unsafe { GetAce(dacl, 0, &mut ace) } == 0 || ace.is_null() {
        return Err(io::Error::other("unexpected-ace"));
    }
    let ace_address = ace as usize;
    if ace_address < acl_address
        || ace_address
            .checked_add(std::mem::size_of::<ACCESS_ALLOWED_ACE>())
            .is_none_or(|v| v > end)
    {
        return Err(io::Error::other("ace-bounds"));
    }
    let ace = unsafe { &*(ace as *const ACCESS_ALLOWED_ACE) };
    let ace_size = ace.Header.AceSize as usize;
    if ace.Header.AceType != 0
        || ace.Header.AceFlags != 0
        || ace.Mask != (FILE_GENERIC_READ | FILE_GENERIC_EXECUTE | if add_file { 2 } else { 0 })
        || ace_size < 16
        || ace_address
            .checked_add(ace_size)
            .is_none_or(|v| v > end || v > acl_address + acl.AclSize as usize)
    {
        return Err(io::Error::other("unexpected-ace"));
    }
    let sid_header =
        unsafe { std::slice::from_raw_parts((&ace.SidStart as *const u32).cast::<u8>(), 8) };
    let sid_len = 8usize + 4 * sid_header[1] as usize;
    if sid_len > ace_size - 8 {
        return Err(io::Error::other("sid-bounds"));
    }
    let mut sid = [0u32; 17];
    let mut size = std::mem::size_of_val(&sid) as u32;
    if unsafe {
        CreateWellKnownSid(
            WinCreatorOwnerRightsSid,
            ptr::null_mut(),
            sid.as_mut_ptr().cast(),
            &mut size,
        )
    } == 0
        || unsafe {
            EqualSid(
                (&ace.SidStart as *const u32).cast_mut().cast(),
                sid.as_mut_ptr().cast(),
            )
        } == 0
    {
        return Err(io::Error::other("unexpected-owner-rights"));
    }
    Ok(())
}

struct Owned {
    path: PathBuf,
    root: Option<File>,
    root_id: Option<(u32, u32, u32)>,
    child: Option<File>,
    child_id: Option<(u32, u32, u32)>,
}
fn phase(value: &str) {
    println!("WP6_PHASE={value}");
}
fn same(path: &Path, id: Option<(u32, u32, u32)>) -> io::Result<()> {
    let named = open_dir(path, FILE_GENERIC_READ)?;
    if Some(info(&named)?) != id {
        return Err(io::Error::other("identity"));
    }
    Ok(())
}
fn absent(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(io::Error::other("absence-unverified")),
    }
}
fn empty(path: &Path) -> io::Result<()> {
    if std::fs::read_dir(path)?.next().transpose()?.is_some() {
        return Err(io::Error::other("not-empty"));
    }
    Ok(())
}
fn dispose(file: &File) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
impl Owned {
    fn cleanup(&mut self) -> io::Result<()> {
        let child_path = self.path.join("sealed");
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| io::Error::other("root-unheld"))?;
        if Some(info(root)?) != self.root_id {
            return Err(io::Error::other("root-held-identity"));
        }
        same(&self.path, self.root_id)?;
        if let Some(child) = self.child.as_ref() {
            if Some(info(child)?) != self.child_id {
                return Err(io::Error::other("child-held-identity"));
            }
            same(&child_path, self.child_id)?;
            empty(&child_path)?;
            same(&self.path, self.root_id)?;
            same(&child_path, self.child_id)?;
            dispose(child)?;
            phase("child-disposition-set");
            drop(self.child.take());
        }
        absent(&child_path)?;
        phase("child-absence-verified");
        same(&self.path, self.root_id)?;
        empty(&self.path)?;
        same(&self.path, self.root_id)?;
        dispose(self.root.as_ref().unwrap())?;
        phase("root-disposition-set");
        drop(self.root.take());
        absent(&self.path)?;
        phase("root-absence-verified");
        Ok(())
    }
}
fn file_info(file: &File) -> io::Result<(u32, u32, u32)> {
    let mut data = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), data.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let data = unsafe { data.assume_init() };
    if data.dwFileAttributes & (0x400 | 0x10) != 0 || data.nNumberOfLinks != 1 {
        return Err(io::Error::other("file-type"));
    }
    Ok((
        data.dwVolumeSerialNumber,
        data.nFileIndexHigh,
        data.nFileIndexLow,
    ))
}
fn file_open(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(ALL_SHARE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}
fn file_same(path: &Path, held: &File) -> io::Result<()> {
    let named = file_open(path, FILE_GENERIC_READ)?;
    if file_info(&named)? != file_info(held)? {
        return Err(io::Error::other("file-identity"));
    }
    Ok(())
}
fn relative_file(
    parent: &File,
    name: &str,
    descriptor: Option<&Descriptor>,
    disposition: u32,
    access: u32,
) -> io::Result<File> {
    let mut name: Vec<u16> = std::ffi::OsStr::new(name).encode_wide().collect();
    let size = (name.len() * 2) as u16;
    let mut unicode = UNICODE_STRING {
        Length: size,
        MaximumLength: size,
        Buffer: name.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &mut unicode,
        Attributes: 0x40,
        SecurityDescriptor: descriptor.map_or(ptr::null_mut(), |v| v.0.cast()),
        SecurityQualityOfService: ptr::null_mut(),
    };
    let mut status_block: IO_STATUS_BLOCK = unsafe { std::mem::zeroed() };
    let mut handle = ptr::null_mut();
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            access,
            &attributes,
            &mut status_block,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            ALL_SHARE,
            disposition,
            FILE_OPEN_REPARSE_POINT | FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT,
            ptr::null(),
            0,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}
fn rename_no_replace(file: &File, dest: &File, name: &str, native: bool) -> io::Result<()> {
    let utf16: Vec<u16> = std::ffi::OsStr::new(name).encode_wide().collect();
    if utf16.is_empty() || name.contains(['\\', '/', ':']) {
        return Err(io::Error::other("name"));
    }
    let bytes = utf16
        .len()
        .checked_mul(2)
        .ok_or_else(|| io::Error::other("length"))?;
    let needed = std::mem::size_of::<FILE_RENAME_INFO>()
        .checked_add(bytes)
        .ok_or_else(|| io::Error::other("length"))?;
    let mut buffer = vec![0u64; (needed + 7) / 8];
    let row = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe {
        (*row).Anonymous.ReplaceIfExists = false;
        (*row).RootDirectory = dest.as_raw_handle();
        (*row).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(
            utf16.as_ptr(),
            std::ptr::addr_of_mut!((*row).FileName).cast::<u16>(),
            utf16.len(),
        );
        if native {
            if std::mem::size_of::<FILE_RENAME_INFO>()
                != std::mem::size_of::<FILE_RENAME_INFORMATION>()
                || std::mem::offset_of!(FILE_RENAME_INFO, FileName)
                    != std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName)
                || std::mem::offset_of!(FILE_RENAME_INFO, RootDirectory)
                    != std::mem::offset_of!(FILE_RENAME_INFORMATION, RootDirectory)
                || std::mem::offset_of!(FILE_RENAME_INFO, FileNameLength)
                    != std::mem::offset_of!(FILE_RENAME_INFORMATION, FileNameLength)
            {
                return Err(io::Error::other("layout"));
            }
            let mut status_block: IO_STATUS_BLOCK = std::mem::zeroed();
            let status = NtSetInformationFile(
                file.as_raw_handle(),
                &mut status_block,
                row.cast(),
                needed as u32,
                FileRenameInformation,
            );
            if status != 0 {
                return Err(io::Error::from_raw_os_error(
                    RtlNtStatusToDosError(status) as i32
                ));
            }
        } else if SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            row.cast(),
            needed as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
fn content(file: &File, expected: &[u8]) -> io::Result<()> {
    file_info(file)?;
    let mut reader = file.try_clone()?;
    reader.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    reader.take(128).read_to_end(&mut bytes)?;
    if bytes != expected {
        return Err(io::Error::other("content"));
    }
    Ok(())
}
fn expected_names(path: &Path, names: &[&str]) -> io::Result<()> {
    let actual = std::fs::read_dir(path)?
        .map(|v| v.map(|e| e.file_name()))
        .collect::<io::Result<std::collections::BTreeSet<_>>>()?;
    let expected = names
        .iter()
        .map(std::ffi::OsString::from)
        .collect::<std::collections::BTreeSet<_>>();
    if actual != expected {
        return Err(io::Error::other("namespace"));
    }
    Ok(())
}
fn result_kind(e: &io::Error) -> &'static str {
    match e.raw_os_error() {
        Some(5) => "access-denied",
        Some(32) => "sharing-violation",
        Some(87) => "invalid-parameter",
        Some(80) | Some(183) => "collision",
        _ => "other",
    }
}
fn do_case(native: bool) -> io::Result<(&'static str, &'static str, &'static str)> {
    let temp = tempfile::tempdir()?;
    let mut owned = Owned {
        path: temp.keep(),
        root: None,
        root_id: None,
        child: None,
        child_id: None,
    };
    println!("WP6_ROOT_CREATED");
    let stage_path = owned.path.join("stage");
    let final_path = owned.path.join("sealed");
    let src_path = stage_path.join("source");
    let col_path = stage_path.join("collision");
    let second_path = stage_path.join("second");
    let dest_path = final_path.join("item");
    let mut stage: Option<File> = None;
    let mut stage_id = None;
    let mut source: Option<File> = None;
    let mut collision: Option<File> = None;
    let mut second: Option<File> = None;
    let mut source_at_final = false;
    let observed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> io::Result<(&'static str, &'static str, &'static str)> {
            owned.root = Some(open_dir(
                &owned.path,
                FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE,
            )?);
            owned.root_id = Some(info(owned.root.as_ref().unwrap())?);
            same(&owned.path, owned.root_id)?;
            empty(&owned.path)?;
            let full = Descriptor::new("D:P(A;;0x001200ab;;;OW)")?;
            let strict = Descriptor::new("D:P(A;;0x001200ab;;;OW)")?;
            let file_sd = Descriptor::new("D:P(A;;GRGX;;;OW)")?;
            stage = Some(create(owned.root.as_ref().unwrap(), "stage", &full)?);
            stage_id = Some(info(stage.as_ref().unwrap())?);
            owned.child = Some(create(owned.root.as_ref().unwrap(), "sealed", &strict)?);
            owned.child_id = Some(info(owned.child.as_ref().unwrap())?);
            same(&owned.path, owned.root_id)?;
            same(&stage_path, stage_id)?;
            same(&final_path, owned.child_id)?;
            restrictive_child(stage.as_ref().unwrap(), true)?;
            restrictive_child(owned.child.as_ref().unwrap(), true)?;
            empty(&stage_path)?;
            empty(&final_path)?;
            expected_names(&owned.path, &["stage", "sealed"])?;
            println!("WP6_STAGE=parents-held");
            if info(stage.as_ref().unwrap())?.0 != info(owned.child.as_ref().unwrap())?.0 {
                return Err(io::Error::other("volume"));
            }
            source = Some(relative_file(
                stage.as_ref().unwrap(),
                "source",
                Some(&file_sd),
                FILE_CREATE,
                FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE,
            )?);
            source.as_mut().unwrap().write_all(b"wp6-source")?;
            source.as_ref().unwrap().sync_all()?;
            collision = Some(relative_file(
                stage.as_ref().unwrap(),
                "collision",
                Some(&file_sd),
                FILE_CREATE,
                FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE,
            )?);
            collision.as_mut().unwrap().write_all(b"wp6-collision")?;
            collision.as_ref().unwrap().sync_all()?;
            restrictive_child(source.as_ref().unwrap(), false)?;
            restrictive_child(collision.as_ref().unwrap(), false)?;
            println!("WP6_STAGE=source-and-collision-held");
            let src = source.as_ref().unwrap();
            let col = collision.as_ref().unwrap();
            file_same(&src_path, src)?;
            println!("WP6_STAGE=source-identity-verified");
            file_same(&col_path, col)?;
            println!("WP6_STAGE=collision-identity-verified");
            content(src, b"wp6-source")?;
            println!("WP6_STAGE=source-bytes-verified");
            content(col, b"wp6-collision")?;
            println!("WP6_STAGE=collision-bytes-verified");
            if file_info(src)? == file_info(col)? {
                return Err(io::Error::other("same-file"));
            }
            expected_names(&stage_path, &["source", "collision"])?;
            expected_names(&final_path, &[])?;
            println!("WP6_STAGE=collision-namespace-verified");
            let c = rename_no_replace(src, stage.as_ref().unwrap(), "collision", native);
            let class = match &c {
                Ok(()) => "unexpected-success",
                Err(e) => result_kind(e),
            };
            println!("WP6_COLLISION_CALL={class}");
            let validation = (|| -> io::Result<()> {
                file_same(&src_path, src)?;
                file_same(&col_path, col)?;
                content(src, b"wp6-source")?;
                content(col, b"wp6-collision")?;
                if file_info(src)? == file_info(col)? {
                    return Err(io::Error::other("same-file"));
                }
                expected_names(&stage_path, &["source", "collision"])?;
                expected_names(&final_path, &[])?;
                Ok(())
            })();
            let check = match &validation {
                Ok(()) => "verified",
                Err(e) => result_kind(e),
            };
            println!("WP6_COLLISION_REVALIDATION={check}");
            validation?;
            if c.is_ok() {
                return Err(io::Error::other("unexpected-success"));
            }
            println!("SI_STAGE=ordinary-collision-observed");
            same(&owned.path, owned.root_id)?;
            same(&stage_path, stage_id)?;
            same(&final_path, owned.child_id)?;
            empty(&final_path)?;
            let insertion =
                match rename_no_replace(src, owned.child.as_ref().unwrap(), "item", native) {
                    Ok(()) => {
                        source_at_final = true;
                        file_same(&dest_path, src)?;
                        absent(&src_path)?;
                        content(src, b"wp6-source")?;
                        "allowed"
                    }
                    Err(e) if result_kind(&e) == "access-denied" => {
                        file_same(&src_path, src)?;
                        content(src, b"wp6-source")?;
                        absent(&dest_path)?;
                        "access-denied"
                    }
                    Err(e) if result_kind(&e) == "sharing-violation" => {
                        file_same(&src_path, src)?;
                        content(src, b"wp6-source")?;
                        absent(&dest_path)?;
                        "sharing-violation"
                    }
                    Err(e) if result_kind(&e) == "invalid-parameter" => {
                        file_same(&src_path, src)?;
                        content(src, b"wp6-source")?;
                        absent(&dest_path)?;
                        "invalid-parameter"
                    }
                    Err(e) => return Err(e),
                };
            expected_names(
                &stage_path,
                if source_at_final {
                    &["collision"]
                } else {
                    &["source", "collision"]
                },
            )?;
            expected_names(&final_path, if source_at_final { &["item"] } else { &[] })?;
            println!("WP6_STAGE=insertion-observed");
            let final_collision = if source_at_final {
                second = Some(relative_file(
                    stage.as_ref().unwrap(),
                    "second",
                    Some(&file_sd),
                    FILE_CREATE,
                    FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE,
                )?);
                second.as_mut().unwrap().write_all(b"wp6-second")?;
                second.as_ref().unwrap().sync_all()?;
                restrictive_child(second.as_ref().unwrap(), false)?;
                let s = second.as_ref().unwrap();
                file_same(&second_path, s)?;
                content(s, b"wp6-second")?;
                if file_info(s)? == file_info(src)? {
                    return Err(io::Error::other("same-file"));
                }
                expected_names(&stage_path, &["collision", "second"])?;
                expected_names(&final_path, &["item"])?;
                let result = rename_no_replace(s, owned.child.as_ref().unwrap(), "item", native);
                if !matches!(&result,Err(e) if result_kind(e)=="collision") {
                    return Err(io::Error::other("collision-not-proven"));
                }
                file_same(&second_path, s)?;
                file_same(&dest_path, src)?;
                content(s, b"wp6-second")?;
                content(src, b"wp6-source")?;
                expected_names(&stage_path, &["collision", "second"])?;
                expected_names(&final_path, &["item"])?;
                "refused"
            } else {
                "unavailable"
            };
            println!("WP6_STAGE=final-collision-observed");
            Ok((class, insertion, final_collision))
        },
    ));
    let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> io::Result<()> {
        same(&owned.path, owned.root_id)?;
        same(&stage_path, stage_id)?;
        same(&final_path, owned.child_id)?;
        expected_names(&owned.path, &["stage", "sealed"])?;
        let mut stage_names = Vec::new();
        let mut final_names = Vec::new();
        if source.is_some() {
            if source_at_final {
                final_names.push("item");
            } else {
                stage_names.push("source");
            }
        }
        if collision.is_some() {
            stage_names.push("collision");
        }
        if second.is_some() {
            stage_names.push("second");
        }
        expected_names(&stage_path, &stage_names)?;
        expected_names(&final_path, &final_names)?;
        if let Some(f) = second.as_ref() {
            file_same(&second_path, f)?;
            content(f, b"wp6-second")?;
            dispose(f)?;
            drop(second.take());
            absent(&second_path)?;
        }
        if let Some(f) = collision.as_ref() {
            file_same(&col_path, f)?;
            content(f, b"wp6-collision")?;
            dispose(f)?;
            drop(collision.take());
            absent(&col_path)?;
        }
        if let Some(f) = source.as_ref() {
            let name = if source_at_final {
                &dest_path
            } else {
                &src_path
            };
            file_same(name, f)?;
            content(f, b"wp6-source")?;
            dispose(f)?;
            drop(source.take());
            absent(name)?;
        }
        absent(&src_path)?;
        absent(&dest_path)?;
        absent(&second_path)?;
        absent(&col_path)?;
        empty(&stage_path)?;
        same(&stage_path, stage_id)?;
        dispose(stage.as_ref().unwrap())?;
        drop(stage.take());
        absent(&stage_path)?;
        owned.cleanup()
    }));
    if !matches!(cleanup, Ok(Ok(()))) {
        println!("WP6_CLEANUP=uncertain");
        std::mem::forget(source);
        std::mem::forget(collision);
        std::mem::forget(second);
        std::mem::forget(stage);
        std::mem::forget(owned);
        return Err(io::Error::other("cleanup"));
    }
    println!("WP6_CLEANUP=verified");
    match observed {
        Ok(Ok(row)) => Ok(row),
        Ok(Err(error)) => {
            println!("WP6_FAILURE={}", result_kind(&error));
            Err(io::Error::other("observation"))
        }
        Err(_) => {
            println!("WP6_FAILURE=panic");
            Err(io::Error::other("observation"))
        }
    }
}
#[test]
fn inert_staged_insertion_api_comparison() {
    println!("SI_TEST_STARTED");
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    for (label, native) in [("win32", false), ("native", true)] {
        println!("SI_CASE_STARTED={label}");
        let (collision, insertion, final_collision) = do_case(native).expect("SI_CONTROL_FAILED");
        println!(
            "SI_CASE={label};collision={collision};insertion={insertion};final-collision={final_collision}"
        );
    }
    println!("SI_RESULT=observed");
}
