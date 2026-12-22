//! Held-object private creation; never changes an existing workspace's authority.
use anyhow::{Result, bail};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation, IsWellKnownSid,
        OWNER_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER, TokenUser, WinLocalSystemSid,
    },
    Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Local(*mut std::ffi::c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}
struct Token(windows_sys::Win32::Foundation::HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn user() -> Result<Vec<usize>> {
    unsafe {
        let mut token = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let token = Token(token);
        let mut length = 0;
        GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut length);
        if length == 0 || length > 65536 {
            bail!("private ownership required");
        }
        let mut storage = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
        if GetTokenInformation(
            token.0,
            TokenUser,
            storage.as_mut_ptr().cast(),
            length,
            &mut length,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(storage)
    }
}
fn check_status(status: u32) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(anyhow::anyhow!("GetSecurityInfo(owner,DACL): {status}"))
    }
}

pub(super) fn create(
    parent: &std::fs::File,
    name: &std::ffi::OsStr,
    directory: bool,
) -> Result<std::fs::File> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::{
        Wdk::{
            Foundation::OBJECT_ATTRIBUTES,
            Storage::FileSystem::{
                FILE_CREATE, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT,
                FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
            },
        },
        Win32::{
            Foundation::{RtlNtStatusToDosError, UNICODE_STRING},
            Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE},
            System::IO::IO_STATUS_BLOCK,
        },
    };
    // FILE_CREATE is exclusive. The explicit descriptor is supplied to the
    // original kernel creation relative to the held parent, with no reopen,
    // ambient pathname, temporary broad ACL, or token mutation.
    unsafe {
        let mut wide: Vec<u16> = name.encode_wide().collect();
        if wide.is_empty() || wide.len() > 32767 || wide.iter().any(|c| [0, 47, 92, 58].contains(c))
        {
            bail!("unsafe child name");
        }
        let length =
            u16::try_from(wide.len() * 2).map_err(|_| anyhow::anyhow!("unsafe child name"))?;
        let mut unicode = UNICODE_STRING {
            Length: length,
            MaximumLength: length,
            Buffer: wide.as_mut_ptr(),
        };
        let storage = user()?;
        let sid = (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        let mut sid_text = ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut sid_text) == 0 {
            return Err(std::io::Error::last_os_error())
                .map_err(|e| anyhow::anyhow!("ConvertSidToStringSidW: {e}"));
        }
        let _sid_text = Local(sid_text.cast());
        let mut len = 0;
        while *sid_text.add(len) != 0 {
            len += 1;
        }
        let sid_string = String::from_utf16(std::slice::from_raw_parts(sid_text, len))
            .map_err(|_| anyhow::anyhow!("invalid owner SID"))?;
        let sddl: Vec<u16> = format!("O:{sid_string}D:P(A;OICI;FA;;;{sid_string})\0")
            .encode_utf16()
            .collect();
        let mut descriptor = ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error()).map_err(|e| {
                anyhow::anyhow!("ConvertStringSecurityDescriptorToSecurityDescriptorW: {e}")
            });
        }
        let _descriptor = Local(descriptor);
        let attributes = OBJECT_ATTRIBUTES {
            Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
            RootDirectory: parent.as_raw_handle(),
            ObjectName: &mut unicode,
            Attributes: 0x40,
            SecurityDescriptor: descriptor.cast(),
            SecurityQualityOfService: ptr::null_mut(),
        };
        let mut status_block: IO_STATUS_BLOCK = std::mem::zeroed();
        let mut handle = ptr::null_mut();
        let status = NtCreateFile(
            &mut handle,
            FILE_GENERIC_READ | FILE_GENERIC_WRITE | if directory { 0 } else { 0x10000 },
            &attributes,
            &mut status_block,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | if directory { 0 } else { 4 },
            FILE_CREATE,
            FILE_OPEN_REPARSE_POINT
                | FILE_SYNCHRONOUS_IO_NONALERT
                | if directory {
                    FILE_DIRECTORY_FILE
                } else {
                    FILE_NON_DIRECTORY_FILE
                },
            ptr::null(),
            0,
        );
        if status < 0 {
            let code = RtlNtStatusToDosError(status);
            if code == 80 || code == 183 {
                return Err(std::io::Error::from_raw_os_error(code as i32).into());
            }
            bail!("NtCreateFile(private object): {code}");
        }
        let file = std::fs::File::from_raw_handle(handle);
        validate(&file)?;
        Ok(file)
    }
}

pub(super) fn validate(file: &std::fs::File) -> Result<()> {
    unsafe {
        let mut sid = ptr::null_mut();
        let mut acl = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        check_status(GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut sid,
            ptr::null_mut(),
            &mut acl,
            ptr::null_mut(),
            &mut descriptor,
        ))?;
        let _descriptor = Local(descriptor);
        let storage = user()?;
        let user = (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        if EqualSid(sid, user) == 0 || acl.is_null() {
            bail!("private ownership required");
        }
        for index in 0..(*acl).AceCount {
            let mut raw = ptr::null_mut();
            if GetAce(acl, index as u32, &mut raw) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let header = &*raw.cast::<ACE_HEADER>();
            match header.AceType {
                1 => (), // Deny ACE cannot broaden authority.
                0 => {
                    let ace = &*raw.cast::<ACCESS_ALLOWED_ACE>();
                    // Data, append, EA, delete-child, attributes, delete, DAC,
                    // owner, generic-write and generic-all are mutation rights.
                    const MUTATE: u32 = 0x40000000 | 0x10000000 | 0x000d0156;
                    if ace.Mask & MUTATE != 0 {
                        let writer = ptr::addr_of!(ace.SidStart).cast_mut().cast();
                        if EqualSid(writer, user) == 0
                            && IsWellKnownSid(writer, WinLocalSystemSid) == 0
                        {
                            bail!("private ownership required");
                        }
                    }
                }
                _ => bail!("unsupported ACL"), // Fail closed on callback/object ACEs.
            }
        }
        Ok(())
    }
}
