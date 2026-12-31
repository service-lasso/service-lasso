//! Held-object private creation; never changes an existing workspace's authority.
use crate::{Error, Result};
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
        Err(Error::Windows {
            operation: "GetSecurityInfo(owner,DACL)",
            code: status,
        })
    }
}

pub(crate) fn create(
    parent: &std::fs::File,
    name: &std::ffi::OsStr,
    directory: bool,
) -> Result<std::fs::File> {
    create_with_delete(parent, name, directory, false)
}

pub(crate) fn create_journal_candidate(parent: &std::fs::File) -> Result<std::fs::File> {
    create_with_delete(parent, "candidate.json".as_ref(), false, true)
}

fn create_with_delete(
    parent: &std::fs::File,
    name: &std::ffi::OsStr,
    directory: bool,
    delete: bool,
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
            Storage::FileSystem::{
                DELETE, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
            },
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
            return Err(Error::UnsafePath);
        }
        let length = u16::try_from(wide.len() * 2).map_err(|_| Error::UnsafePath)?;
        let mut unicode = UNICODE_STRING {
            Length: length,
            MaximumLength: length,
            Buffer: wide.as_mut_ptr(),
        };
        let storage = user()?;
        let sid = (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        let mut sid_text = ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut sid_text) == 0 {
            return Err(crate::Error::Windows {
                operation: "ConvertSidToStringSidW",
                code: std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32,
            });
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
            return Err(crate::Error::Windows {
                operation: "ConvertStringSecurityDescriptorToSecurityDescriptorW",
                code: std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32,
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
            FILE_GENERIC_READ | FILE_GENERIC_WRITE | if delete { DELETE } else { 0 },
            &attributes,
            &mut status_block,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | if delete { 0 } else { FILE_SHARE_WRITE },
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
            return Err(crate::Error::Windows {
                operation: if directory {
                    "NtCreateFile(private directory)"
                } else {
                    "NtCreateFile(private file)"
                },
                code,
            });
        }
        let file = std::fs::File::from_raw_handle(handle);
        validate(&file)?;
        Ok(file)
    }
}

/// Rename the exact held candidate into the held directory, without replacement.
pub(crate) fn publish_journal(parent: &std::fs::File, candidate: &std::fs::File) -> Result<()> {
    use windows_sys::{
        Wdk::Storage::FileSystem::{
            FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
        },
        Win32::{Foundation::RtlNtStatusToDosError, System::IO::IO_STATUS_BLOCK},
    };
    const NAME: [u16; 12] = [106, 111, 117, 114, 110, 97, 108, 46, 106, 115, 111, 110];
    // The variable-sized NT structure must retain native pointer alignment.
    let offset = std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName);
    let length = offset + NAME.len() * 2;
    let mut buffer = vec![0usize; length.div_ceil(std::mem::size_of::<usize>())];
    unsafe {
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
        (*info).Anonymous.ReplaceIfExists = false;
        (*info).RootDirectory = parent.as_raw_handle();
        (*info).FileNameLength = (NAME.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(NAME.as_ptr(), (*info).FileName.as_mut_ptr(), NAME.len());
        let mut status_block: IO_STATUS_BLOCK = std::mem::zeroed();
        let status = NtSetInformationFile(
            candidate.as_raw_handle(),
            &mut status_block,
            info.cast(),
            length as u32,
            FileRenameInformation,
        );
        if status < 0 {
            return Err(
                std::io::Error::from_raw_os_error(RtlNtStatusToDosError(status) as i32).into(),
            );
        }
    }
    Ok(())
}

pub(crate) fn validate(file: &std::fs::File) -> Result<()> {
    validate_access(file, false)
}
pub(crate) fn validate_private(file: &std::fs::File) -> Result<()> {
    validate_access(file, true)
}
fn validate_access(file: &std::fs::File, private: bool) -> Result<()> {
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
                    if ace.Mask & (MUTATE | if private { 0x80000000 | 0x00000089 } else { 0 }) != 0
                    {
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

/// Existing current-user DPAPI envelope only; never writes a credential or key.
pub(crate) fn unprotect(encoded: &str) -> Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPT_STRING_BASE64, CRYPTPROTECT_UI_FORBIDDEN, CryptStringToBinaryW,
        CryptUnprotectData,
    };
    if encoded.len() > crate::MAX_BYTES {
        return Err(Error::Oversized);
    }
    let wide: Vec<u16> = encoded.encode_utf16().collect();
    let mut len = 0;
    unsafe {
        if CryptStringToBinaryW(
            wide.as_ptr(),
            wide.len() as u32,
            CRYPT_STRING_BASE64,
            ptr::null_mut(),
            &mut len,
            ptr::null_mut(),
            ptr::null_mut(),
        ) == 0
        {
            return Err(Error::Corrupt);
        }
        if len as usize > crate::MAX_BYTES {
            return Err(Error::Oversized);
        }
        let mut ciphertext = vec![0u8; len as usize];
        if CryptStringToBinaryW(
            wide.as_ptr(),
            wide.len() as u32,
            CRYPT_STRING_BASE64,
            ciphertext.as_mut_ptr(),
            &mut len,
            ptr::null_mut(),
            ptr::null_mut(),
        ) == 0
        {
            return Err(Error::Corrupt);
        }
        let input = CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: ciphertext.as_mut_ptr(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        if CryptUnprotectData(
            &input,
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        ) == 0
        {
            return Err(Error::Corrupt);
        }
        let _allocation = Local(output.pbData.cast());
        if output.cbData == 0 || output.pbData.is_null() {
            return Err(Error::Corrupt);
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = if bytes.is_empty() || bytes.len() > crate::MAX_BYTES {
            Err(Error::Oversized)
        } else {
            Ok(bytes.to_vec())
        };
        bytes.fill(0);
        result
    }
}

pub(crate) fn current_sid() -> Result<String> {
    unsafe {
        let storage = user()?;
        let sid = (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid;
        let mut text = ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(Error::Owner);
        }
        let _text = Local(text.cast());
        let mut len = 0;
        while *text.add(len) != 0 {
            len += 1;
        }
        String::from_utf16(std::slice::from_raw_parts(text, len)).map_err(|_| Error::Corrupt)
    }
}

#[cfg(test)]
pub(crate) fn protect_fixture(bytes: &[u8]) -> String {
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPT_STRING_BASE64, CRYPT_STRING_NOCRLF, CRYPTPROTECT_UI_FORBIDDEN,
        CryptBinaryToStringW, CryptProtectData,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        assert_ne!(
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output
            ),
            0
        );
        let _output = Local(output.pbData.cast());
        let mut len = 0;
        assert_ne!(
            CryptBinaryToStringW(
                output.pbData,
                output.cbData,
                CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF,
                ptr::null_mut(),
                &mut len
            ),
            0
        );
        let mut encoded = vec![0u16; len as usize];
        assert_ne!(
            CryptBinaryToStringW(
                output.pbData,
                output.cbData,
                CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF,
                encoded.as_mut_ptr(),
                &mut len
            ),
            0
        );
        String::from_utf16(encoded[..len as usize].split(|c| *c == 0).next().unwrap()).unwrap()
    }
}

#[cfg(test)]
mod broker_envelope_tests {
    #[test]
    fn empty_dpapi_plaintext_is_refused() {
        let ciphertext = super::protect_fixture(&[]);
        assert!(matches!(
            super::unprotect(&ciphertext),
            Err(crate::Error::Corrupt)
        ));
    }
}
