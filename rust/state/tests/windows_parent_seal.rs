#![cfg(windows)]
//! Generated hosted-only parent-seal comparison control; no image or process.
use std::{
    fs::{File, OpenOptions},
    io,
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
        Foundation::{NtQueryObject, OBJECT_ATTRIBUTES, ObjectBasicInformation},
        Storage::FileSystem::{
            FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT,
            FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
        },
    },
    Win32::{
        Foundation::{LocalFree, RtlNtStatusToDosError, UNICODE_STRING},
        Security::{
            ACCESS_ALLOWED_ACE, ACL,
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
            GetKernelObjectSecurity, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
            SE_DACL_PROTECTED, SetKernelObjectSecurity, WinCreatorOwnerRightsSid,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_INFO,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
            FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, FileDispositionInfo, GetFileInformationByHandle,
            GetVolumeInformationByHandleW, SetFileInformationByHandle, WRITE_DAC,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};
const ALL_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const ACCESS_DENIED: i32 = 5;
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
fn create(parent: &File, selected_name: &str, sd: &Descriptor, sharing: u32) -> io::Result<File> {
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
            sharing,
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
    println!("WP5_PHASE={value}");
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
#[repr(C)]
struct ObjectBasic {
    attributes: u32,
    granted_access: u32,
    handle_count: u32,
    pointer_count: u32,
    reserved: [u32; 10],
}
fn parent_rights(file: &File) -> io::Result<(bool, bool)> {
    let mut value = std::mem::MaybeUninit::<ObjectBasic>::zeroed();
    let mut returned = 0;
    let status = unsafe {
        NtQueryObject(
            file.as_raw_handle(),
            ObjectBasicInformation,
            value.as_mut_ptr().cast(),
            std::mem::size_of::<ObjectBasic>() as u32,
            &mut returned,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    if returned as usize != std::mem::size_of::<ObjectBasic>() {
        return Err(io::Error::other("object-information-size"));
    }
    let value = unsafe { value.assume_init() };
    Ok((
        value.granted_access & 0x2 != 0,
        value.granted_access & DELETE_CHILD != 0,
    ))
}
fn has_granted(file: &File, mask: u32) -> io::Result<bool> {
    let mut value = std::mem::MaybeUninit::<ObjectBasic>::zeroed();
    let mut returned = 0;
    let status = unsafe {
        NtQueryObject(
            file.as_raw_handle(),
            ObjectBasicInformation,
            value.as_mut_ptr().cast(),
            std::mem::size_of::<ObjectBasic>() as u32,
            &mut returned,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    if returned as usize != std::mem::size_of::<ObjectBasic>() {
        return Err(io::Error::other("object-information-size"));
    }
    Ok(unsafe { value.assume_init() }.granted_access & mask == mask)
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
fn outcome(
    result: io::Result<File>,
    path: &Path,
    files: &mut Vec<(PathBuf, File)>,
) -> io::Result<&'static str> {
    match result {
        Ok(f) => {
            files.push((path.to_owned(), f));
            let held = &files.last().unwrap().1;
            file_info(held)?;
            restrictive_child(held, false)?;
            file_same(path, held)?;
            Ok("allowed")
        }
        Err(e) if e.raw_os_error() == Some(ACCESS_DENIED) => Ok("access-denied"),
        Err(e) if e.raw_os_error() == Some(32) => Ok("sharing-violation"),
        Err(e) => Err(e),
    }
}
fn names(parent: &Path, files: &[(PathBuf, File)]) -> io::Result<()> {
    let actual = std::fs::read_dir(parent)?
        .map(|v| v.map(|e| e.file_name()))
        .collect::<io::Result<std::collections::BTreeSet<_>>>()?;
    let wanted = files
        .iter()
        .map(|(path, _)| path.file_name().unwrap().to_os_string())
        .collect::<std::collections::BTreeSet<_>>();
    if actual != wanted {
        return Err(io::Error::other("namespace"));
    }
    for (path, file) in files {
        file_same(path, file)?;
    }
    Ok(())
}
fn run_case(
    exclusive: bool,
) -> io::Result<(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    let temp = tempfile::tempdir()?;
    let mut owned = Owned {
        path: temp.keep(),
        root: None,
        root_id: None,
        child: None,
        child_id: None,
    };
    println!("WP5_ROOT_CREATED");
    let parent = owned.path.join("sealed");
    let mut old: Option<File> = None;
    let mut files: Vec<(PathBuf, File)> = Vec::new();
    let observed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> io::Result<(&'static str,&'static str,&'static str,&'static str,&'static str)> {
        owned.root=Some(open_dir(&owned.path, FILE_GENERIC_READ|FILE_GENERIC_WRITE|DELETE)?);
        owned.root_id=Some(info(owned.root.as_ref().unwrap())?);
        same(&owned.path,owned.root_id)?; empty(&owned.path)?; println!("WP5_STAGE=root-held");
        let permissive=Descriptor::new("D:P(A;;0x001200ab;;;OW)")?;
        let sealed=Descriptor::new("D:P(A;;GRGX;;;OW)")?;
        let sharing=if exclusive { FILE_SHARE_READ } else { ALL_SHARE };
        owned.child=Some(create(owned.root.as_ref().unwrap(),"sealed",&permissive,sharing)?);
        owned.child_id=Some(info(owned.child.as_ref().unwrap())?); println!("WP5_STAGE=parent-created");
        same(&owned.path,owned.root_id)?; same(&parent,owned.child_id)?;
        restrictive_child(owned.child.as_ref().unwrap(),true)?; names(&parent,&files)?;
        let (add,delete_child)=parent_rights(owned.child.as_ref().unwrap())?;
        if !add || !delete_child { return Err(io::Error::other("rights")); } println!("WP5_STAGE=parent-verified");
        if !has_granted(owned.child.as_ref().unwrap(), WRITE_DAC)? { return Err(io::Error::other("creator-write-dac")); }
        println!("WP5_STAGE=creator-write-dac-verified");
        let old_open=match open_dir(&parent,0x2 | 0x80 | 0x100000) {
            Ok(f) => { let (add, _) = parent_rights(&f)?; if !add || !has_granted(&f, 0x80)? { return Err(io::Error::other("observer-rights")); } if Some(info(&f)?)!=owned.child_id { return Err(io::Error::other("identity")); } old=Some(f); "allowed" },
            Err(e) if e.raw_os_error()==Some(ACCESS_DENIED) => "access-denied",
            Err(e) if e.raw_os_error()==Some(32) => "sharing-violation", Err(e)=>return Err(e),
        };
        println!("WP5_STAGE=old-observed");
        same(&parent,owned.child_id)?; names(&parent,&files)?;
        let before_abs_path=parent.join("before-original");
        let before_abs=outcome(relative_file(owned.child.as_ref().unwrap(),"before-original",Some(&sealed),FILE_CREATE,FILE_GENERIC_READ|FILE_GENERIC_WRITE|DELETE),&before_abs_path,&mut files)?;
        println!("WP5_STAGE=before-original-observed");
        same(&owned.path,owned.root_id)?; same(&parent,owned.child_id)?; names(&parent,&files)?;
        let before_old_path=parent.join("before-relative");
        let before_old=if let Some(handle)=old.as_ref() { outcome(relative_file(handle,"before-relative",Some(&sealed),FILE_CREATE,FILE_GENERIC_READ|FILE_GENERIC_WRITE|DELETE),&before_old_path,&mut files)? } else { "unavailable" };
        println!("WP5_STAGE=before-relative-observed");
        same(&owned.path,owned.root_id)?; same(&parent,owned.child_id)?; names(&parent,&files)?;
        if unsafe { SetKernelObjectSecurity(owned.child.as_ref().unwrap().as_raw_handle(), DACL_SECURITY_INFORMATION, sealed.0) }==0 { return Err(io::Error::last_os_error()); }
        println!("WP5_STAGE=seal-call-succeeded");
        let mut volume_flags=0u32;
        if unsafe { GetVolumeInformationByHandleW(owned.child.as_ref().unwrap().as_raw_handle(),ptr::null_mut(),0,ptr::null_mut(),ptr::null_mut(),&mut volume_flags,ptr::null_mut(),0) } == 0 { return Err(io::Error::last_os_error()); }
        if volume_flags & 0x8 == 0 { return Err(io::Error::other("persistent-acl-unavailable")); }
        println!("WP5_STAGE=seal-volume-verified");
        drop(Captured::read(owned.child.as_ref().unwrap())?);
        println!("WP5_STAGE=seal-readback-complete");
        restrictive_child(owned.child.as_ref().unwrap(),false)?;
        println!("WP5_STAGE=sealed-verified");
        same(&parent,owned.child_id)?; names(&parent,&files)?;
        let after_abs_path=parent.join("after-original");
        let after_abs=outcome(relative_file(owned.child.as_ref().unwrap(),"after-original",Some(&sealed),FILE_CREATE,FILE_GENERIC_READ|FILE_GENERIC_WRITE|DELETE),&after_abs_path,&mut files)?;
        println!("WP5_STAGE=after-original-observed");
        same(&owned.path,owned.root_id)?; same(&parent,owned.child_id)?; names(&parent,&files)?;
        let after_old_path=parent.join("after-relative");
        let after_old=if let Some(handle)=old.as_ref() { outcome(relative_file(handle,"after-relative",Some(&sealed),FILE_CREATE,FILE_GENERIC_READ|FILE_GENERIC_WRITE|DELETE),&after_old_path,&mut files)? } else { "unavailable" };
        same(&owned.path,owned.root_id)?; same(&parent,owned.child_id)?; names(&parent,&files)?;
        println!("WP5_STAGE=after-relative-observed");
        Ok((old_open,before_abs,before_old,after_abs,after_old))
    }));
    let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> io::Result<()> {
        same(&owned.path, owned.root_id)?;
        same(&parent, owned.child_id)?;
        names(&parent, &files)?;
        drop(old.take());
        while let Some((path, held)) = files.last() {
            same(&parent, owned.child_id)?;
            file_same(path, held)?;
            dispose(held)?;
            let (path, held) = files.pop().unwrap();
            drop(held);
            absent(&path)?;
        }
        names(&parent, &files)?;
        owned.cleanup()
    }));
    if !matches!(cleanup, Ok(Ok(()))) {
        println!("WP5_CLEANUP=uncertain");
        std::mem::forget(files);
        std::mem::forget(old);
        std::mem::forget(owned);
        return Err(io::Error::other("cleanup"));
    }
    println!("WP5_CLEANUP=verified");
    match observed {
        Ok(Ok(row)) => Ok(row),
        Ok(Err(error)) => {
            let value = match error.raw_os_error() {
                Some(5) => "access-denied",
                Some(32) => "sharing-violation",
                _ => "other",
            };
            println!("WP5_FAILURE={value}");
            Err(io::Error::other("observation"))
        }
        Err(_) => {
            println!("WP5_FAILURE=panic");
            Err(io::Error::other("observation"))
        }
    }
}
#[test]
fn inert_one_way_seal_comparison() {
    println!("WP5_TEST_STARTED");
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    for (label, exclusive) in [("exclusive", true), ("all-share", false)] {
        println!("WP5_CASE_STARTED={label}");
        let (old, before_abs, before_old, after_abs, after_old) =
            run_case(exclusive).expect("WP5_CONTROL_FAILED");
        println!(
            "WP5_CASE={label};old={old};before-original={before_abs};before-relative={before_old};after-original={after_abs};after-relative={after_old}"
        );
    }
    println!("WP5_RESULT=observed");
}
