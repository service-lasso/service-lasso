//! Windows-only generated certificate fixture; no product permission changes.
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, LocalFree},
    Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
        DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW,
        FILE_ATTRIBUTE_NORMAL, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle,
    },
};

fn open(path: &Path, directory: bool) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        );
    let file = opts.open(path)?;
    if file.metadata()?.is_dir() != directory {
        return Err(io::Error::other("generated fixture type"));
    }
    Ok(file)
}
fn identity(file: &File, directory: bool) -> io::Result<(u32, u32, u32)> {
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    if info.dwFileAttributes & 0x400 != 0
        || (info.dwFileAttributes & 0x10 != 0) != directory
        || (info.nFileIndexHigh == 0 && info.nFileIndexLow == 0)
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(io::Error::other("generated fixture identity"));
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}
struct Descriptor(*mut std::ffi::c_void);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub struct Fixture {
    anchor: File,
    anchor_path: std::path::PathBuf,
    anchor_id: (u32, u32, u32),
    descriptor: Descriptor,
}
impl Fixture {
    pub fn new(anchor_path: &Path) -> io::Result<Self> {
        let anchor = open(anchor_path, true)?;
        let anchor_id = identity(&anchor, true)?;
        if identity(&open(anchor_path, true)?, true)? != anchor_id {
            return Err(io::Error::other("generated anchor changed"));
        }
        let mut owner = ptr::null_mut();
        let mut dacl = ptr::null_mut();
        let mut raw = ptr::null_mut();
        let status = unsafe {
            GetSecurityInfo(
                anchor.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut raw,
            )
        };
        let descriptor = Descriptor(raw);
        if status != 0 || owner.is_null() || dacl.is_null() || raw.is_null() {
            return Err(io::Error::other("generated descriptor unavailable"));
        }
        Ok(Self {
            anchor,
            anchor_path: anchor_path.to_owned(),
            anchor_id,
            descriptor,
        })
    }
    fn stable(&self, parent: &Path, held: &File, expected: (u32, u32, u32)) -> io::Result<()> {
        if identity(&self.anchor, true)? != self.anchor_id
            || identity(&open(&self.anchor_path, true)?, true)? != self.anchor_id
            || identity(held, true)? != expected
            || identity(&open(parent, true)?, true)? != expected
        {
            return Err(io::Error::other("generated parent changed"));
        }
        Ok(())
    }
    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor.0,
            bInheritHandle: 0,
        }
    }
    pub fn directory(&self, path: &Path) -> io::Result<File> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("generated parent unavailable"))?;
        let held = open(parent, true)?;
        let parent_id = identity(&held, true)?;
        self.stable(parent, &held, parent_id)?;
        let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let attrs = self.attributes();
        if unsafe { CreateDirectoryW(name.as_ptr(), &attrs) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let child = open(path, true)?;
        let child_id = identity(&child, true)?;
        self.stable(parent, &held, parent_id)?;
        if identity(&open(path, true)?, true)? != child_id {
            return Err(io::Error::other("generated child changed"));
        }
        Ok(child)
    }
    pub fn file(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("generated parent unavailable"))?;
        let held = open(parent, true)?;
        let parent_id = identity(&held, true)?;
        self.stable(parent, &held, parent_id)?;
        let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let attrs = self.attributes();
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &attrs,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut file = unsafe { File::from_raw_handle(handle) };
        let id = identity(&file, false)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        self.stable(parent, &held, parent_id)?;
        if identity(&open(path, false)?, false)? != id || identity(&file, false)? != id {
            return Err(io::Error::other("generated file changed"));
        }
        Ok(())
    }
}
