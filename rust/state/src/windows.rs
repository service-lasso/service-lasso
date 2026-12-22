//! Held-object private creation; never changes an existing workspace's authority.
use crate::{Error, Result};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo,
        },
        DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorDacl,
        GetSecurityDescriptorOwner, GetTokenInformation, IsWellKnownSid,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
        TokenUser, WinLocalSystemSid,
    },
    Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        READ_CONTROL, ReOpenFile, WRITE_DAC, WRITE_OWNER,
    },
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
            return Err(Error::Owner);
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
        Err(std::io::Error::from_raw_os_error(status as i32).into())
    }
}

pub(crate) fn secure_new(file: &std::fs::File) -> Result<()> {
    // Only called for an object this operation created exclusively. ReOpenFile
    // requests security rights on that same held object without resolving a path.
    unsafe {
        let reopened = ReOpenFile(
            file.as_raw_handle(),
            READ_CONTROL | WRITE_DAC | WRITE_OWNER,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_FLAG_BACKUP_SEMANTICS,
        );
        if reopened == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().into());
        }
        let reopened = std::fs::File::from_raw_handle(reopened);
        let storage = user()?;
        let sid = (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        let mut sid_text = ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut sid_text) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let _sid_text = Local(sid_text.cast());
        let mut len = 0;
        while *sid_text.add(len) != 0 {
            len += 1;
        }
        let sid_string = String::from_utf16(std::slice::from_raw_parts(sid_text, len))
            .map_err(|_| Error::Owner)?;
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
            return Err(std::io::Error::last_os_error().into());
        }
        let _descriptor = Local(descriptor);
        let mut owner = ptr::null_mut();
        let mut defaulted = 0;
        let mut acl = ptr::null_mut();
        let mut present = 0;
        if GetSecurityDescriptorOwner(descriptor, &mut owner, &mut defaulted) == 0
            || GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted) == 0
            || present == 0
            || acl.is_null()
        {
            return Err(Error::Owner);
        }
        check_status(SetSecurityInfo(
            reopened.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            ptr::null_mut(),
            acl,
            ptr::null_mut(),
        ))?;
    }
    validate(file)
}

pub(crate) fn validate(file: &std::fs::File) -> Result<()> {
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
            return Err(Error::Owner);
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
                            return Err(Error::Owner);
                        }
                    }
                }
                _ => return Err(Error::Owner), // Fail closed on callback/object ACEs.
            }
        }
        Ok(())
    }
}
