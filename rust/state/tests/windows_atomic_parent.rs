#![cfg(windows)]
//! Generated hosted-only feasibility control; no image or child process.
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
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_CREATE, FILE_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT,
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
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ALL_ACCESS, FILE_ATTRIBUTE_NORMAL,
            FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, FileDispositionInfo, GetFileInformationByHandle,
            GetVolumeInformationByHandleW, SetFileInformationByHandle, WRITE_DAC,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};
const ALL_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const DELETE_CHILD: u32 = 0x40;
const ACCESS_DENIED: i32 = 5;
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
            FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE | WRITE_DAC,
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
    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast(), self.len) }
    }
    fn restore(&mut self, file: &File) -> io::Result<()> {
        if unsafe {
            SetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                self.words.as_mut_ptr().cast(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
fn private_root(file: &File) -> io::Result<()> {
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
        || ace.Header.AceFlags != 3
        || ace.Mask != FILE_ALL_ACCESS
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

struct Guard {
    root_path: PathBuf,
    temp_parent: Option<File>,
    root: Option<File>,
    root_expected: Option<(u32, u32, u32)>,
    parent: Option<File>,
    expected: Option<(u32, u32, u32)>,
    original: Option<Captured>,
    attempted: bool,
    cleaned: bool,
}
impl Guard {
    fn new() -> io::Result<Self> {
        let parent_path = std::env::temp_dir();
        let temp_parent = open_dir(&parent_path, FILE_GENERIC_READ | FILE_GENERIC_WRITE)?;
        let mut nonce = [0u8; 16];
        let status = unsafe {
            windows_sys::Win32::Security::Cryptography::BCryptGenRandom(
                ptr::null_mut(),
                nonce.as_mut_ptr(),
                nonce.len() as u32,
                windows_sys::Win32::Security::Cryptography::BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status < 0 {
            return Err(io::Error::other("random"));
        }
        let name = format!(
            "wp1-{}",
            nonce.iter().map(|v| format!("{v:02x}")).collect::<String>()
        );
        let mut guard = Self {
            root_path: parent_path.join(&name),
            temp_parent: Some(temp_parent),
            root: None,
            root_expected: None,
            parent: None,
            expected: None,
            original: None,
            attempted: false,
            cleaned: false,
        };
        let private = Descriptor::new("D:P(A;OICI;FA;;;OW)")?;
        let root = create(guard.temp_parent.as_ref().unwrap(), &name, &private)?;
        guard.root = Some(root);
        guard.root_expected = Some(info(guard.root.as_ref().unwrap())?);
        guard.root_same()?;
        private_root(guard.root.as_ref().unwrap())?;
        Ok(guard)
    }
    fn path(&self) -> PathBuf {
        self.root_path.join("sealed")
    }
    fn root_same(&self) -> io::Result<()> {
        let named = open_dir(&self.root_path, FILE_GENERIC_READ)?;
        if Some(info(&named)?) != self.root_expected {
            return Err(io::Error::other("root-identity"));
        }
        Ok(())
    }
    fn named_same(&self) -> io::Result<()> {
        self.root_same()?;
        let named = open_dir(&self.path(), FILE_GENERIC_READ)?;
        if Some(info(&named)?) != self.expected {
            return Err(io::Error::other("identity"));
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
    fn cleanup(&mut self) -> io::Result<()> {
        self.attempted = true;
        if self.root.is_none() {
            return match std::fs::symlink_metadata(&self.root_path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    self.cleaned = true;
                    Ok(())
                }
                _ => Err(io::Error::other("uncertain-root")),
            };
        }
        self.root_same()?;
        if self.parent.is_some() {
            self.named_same()?;
            let file = self.parent.as_ref().unwrap();
            if let Some(original) = self.original.as_mut() {
                let full = Descriptor::new("D:P(A;OICI;FA;;;OW)")?;
                if unsafe {
                    SetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, full.0)
                } == 0
                {
                    return Err(io::Error::last_os_error());
                }
                original.restore(file)?;
                if Captured::read(file)?.bytes() != original.bytes() {
                    return Err(io::Error::other("descriptor-restore"));
                }
            }
            self.named_same()?;
            Self::dispose(self.parent.as_ref().unwrap())?;
            drop(self.parent.take());
        }
        match std::fs::symlink_metadata(self.path()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err(io::Error::other("uncertain-parent")),
        }
        self.root_same()?;
        Self::dispose(self.root.as_ref().unwrap())?;
        drop(self.root.take());
        match std::fs::symlink_metadata(&self.root_path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err(io::Error::other("uncertain-root")),
        }
        drop(self.temp_parent.take());
        self.cleaned = true;
        Ok(())
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        if self.cleaned {
            return;
        }
        if !self.attempted && self.cleanup().is_ok() {
            return;
        }
        if let Some(parent) = self.parent.take() {
            std::mem::forget(parent);
        }
        if let Some(root) = self.root.take() {
            std::mem::forget(root);
        }
        if let Some(temp_parent) = self.temp_parent.take() {
            std::mem::forget(temp_parent);
        }
        eprintln!("WP1_CLEANUP_UNCERTAIN");
    }
}
fn denied(path: &Path, access: u32) -> io::Result<bool> {
    match open_dir(path, access) {
        Ok(_) => Ok(false),
        Err(e) if e.raw_os_error() == Some(ACCESS_DENIED) => Ok(true),
        Err(_) => Err(io::Error::other("unexpected-access-status")),
    }
}
#[test]
fn atomic_restricted_parent_and_cleanup() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let mut guard = Guard::new().expect("WP1_ROOT_CREATION_FAILED");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> io::Result<(bool, bool, &'static str)> {
            let descriptor = Descriptor::new("D:P(A;;GRGX;;;OW)")?;
            guard.root_same()?;
            let parent = create(guard.root.as_ref().unwrap(), "sealed", &descriptor)?;
            guard.parent = Some(parent);
            guard.expected = Some(info(guard.parent.as_ref().unwrap())?);
            guard.original = Some(Captured::read(guard.parent.as_ref().unwrap())?);
            guard.named_same()?;
            let write_dac_denied = denied(&guard.path(), WRITE_DAC)?;
            guard.named_same()?;
            let delete_child_denied = denied(&guard.path(), DELETE_CHILD)?;
            guard.named_same()?;
            let delete_open = match open_dir(&guard.path(), DELETE) {
                Ok(_) => "allowed",
                Err(e) if e.raw_os_error() == Some(ACCESS_DENIED) => "access-denied",
                Err(_) => return Err(io::Error::other("unexpected-delete-status")),
            };
            guard.named_same()?;
            Ok((write_dac_denied, delete_child_denied, delete_open))
        },
    ));
    let cleanup = guard.cleanup();
    assert!(cleanup.is_ok(), "WP1_CLEANUP_UNCERTAIN");
    println!("WP1_CLEANUP=verified");
    let (write_dac_denied, delete_child_denied, delete_open) = match result {
        Ok(Ok(values)) => values,
        Ok(Err(error)) => {
            let category = match error.raw_os_error() {
                Some(5) => "access-denied",
                Some(32) => "sharing-violation",
                _ => "other",
            };
            println!("WP1_FAILURE={category}");
            panic!("WP1_CREATION_OR_OBSERVATION_FAILED");
        }
        Err(_) => {
            println!("WP1_FAILURE=panic");
            panic!("WP1_PANIC");
        }
    };
    assert!(
        write_dac_denied && delete_child_denied,
        "WP1_ACCESS_NOT_DENIED"
    );
    println!(
        "WP1_ATOMIC_CREATE=success;WRITE_DAC=access-denied;DELETE_CHILD=access-denied;DELETE_OPEN={delete_open};CLEANUP=verified"
    );
}
