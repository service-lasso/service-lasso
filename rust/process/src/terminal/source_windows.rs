//! Windows counterpart of the held terminal declaration. No path or byte projection.
use crate::failure;
use serde_json::Value;
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{FileExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            NtCreateFile, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
            FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT,
        },
    },
    Win32::{
        Foundation::{RtlNtStatusToDosError, UNICODE_STRING},
        Storage::FileSystem::{
            FileBasicInfo, FileIdInfo, FileStandardInfo, GetFileInformationByHandleEx,
            FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
            FILE_ID_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};

const SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

fn directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(SHARE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn relative(parent: &File, name: &OsStr, directory: bool) -> io::Result<File> {
    let mut wide: Vec<_> = name.encode_wide().collect();
    if wide.is_empty()
        || wide.len() > 255
        || name == "."
        || name == ".."
        || wide.iter().any(|c| [0, 47, 92, 58].contains(c))
    {
        return Err(failure("invalid terminal source member"));
    }
    let length = (wide.len() * 2) as u16;
    let mut unicode = UNICODE_STRING {
        Length: length,
        MaximumLength: length,
        Buffer: wide.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &mut unicode,
        Attributes: 0x40, // OBJ_CASE_INSENSITIVE
        SecurityDescriptor: ptr::null_mut(),
        SecurityQualityOfService: ptr::null_mut(),
    };
    let mut status_block = IO_STATUS_BLOCK::default();
    let mut handle = ptr::null_mut();
    let kind = if directory {
        FILE_DIRECTORY_FILE
    } else {
        FILE_NON_DIRECTORY_FILE
    };
    // The parent, name and output storage remain live across this synchronous
    // open. FILE_OPEN cannot create or truncate the selected member.
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            FILE_GENERIC_READ,
            &attributes,
            &mut status_block,
            ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            SHARE,
            FILE_OPEN,
            FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT | kind,
            ptr::null(),
            0,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    // Successful NtCreateFile transfers this one handle to the File.
    Ok(unsafe { File::from_raw_handle(handle) })
}

#[derive(PartialEq, Eq)]
struct Stamp {
    volume: u64,
    id: [u8; 16],
    changes: Option<(i64, i64, i64)>,
}

fn stamp(file: &File, directory: bool) -> io::Result<Stamp> {
    macro_rules! info {
        ($class:ident, $ty:ty) => {{
            let mut value = <$ty>::default();
            // Each class below is paired with its documented output structure.
            if unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    $class,
                    ptr::addr_of_mut!(value).cast(),
                    size_of::<$ty>() as u32,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            value
        }};
    }
    let basic = info!(FileBasicInfo, FILE_BASIC_INFO);
    let standard = info!(FileStandardInfo, FILE_STANDARD_INFO);
    let identity = info!(FileIdInfo, FILE_ID_INFO);
    if basic.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || standard.DeletePending
        || standard.Directory != directory
        || identity.FileId.Identifier == [0; 16]
        || (!directory
            && (standard.NumberOfLinks != 1
                || !(1..=lasso_state::MAX_NATIVE_BYTES as i64).contains(&standard.EndOfFile)))
    {
        return Err(failure("invalid terminal source"));
    }
    Ok(Stamp {
        volume: identity.VolumeSerialNumber,
        id: identity.FileId.Identifier,
        changes: (!directory).then_some((
            basic.ChangeTime,
            basic.LastWriteTime,
            standard.EndOfFile,
        )),
    })
}

pub struct SourceBinding {
    root: PathBuf,
    catalog: File,
    service: File,
    manifest: File,
    original: Stamp,
    expected: Value,
}

impl SourceBinding {
    pub fn capture(root: &Path, expected: &Value) -> io::Result<Self> {
        if !root.is_absolute() || fs::canonicalize(root)? != root {
            return Err(failure("noncanonical terminal source"));
        }
        let catalog = directory(root.parent().ok_or_else(|| failure("missing catalog"))?)?;
        stamp(&catalog, true)?;
        let service = relative(
            &catalog,
            root.file_name().ok_or_else(|| failure("missing service"))?,
            true,
        )?;
        stamp(&service, true)?;
        let manifest = relative(&service, OsStr::new("service.json"), false)?;
        let original = stamp(&manifest, false)?;
        let binding = Self {
            root: root.to_owned(),
            catalog,
            service,
            manifest,
            original,
            expected: expected.clone(),
        };
        binding.verify()?;
        Ok(binding)
    }

    fn verify_names(&self) -> io::Result<()> {
        let parent = self
            .root
            .parent()
            .ok_or_else(|| failure("missing catalog"))?;
        let name = self
            .root
            .file_name()
            .ok_or_else(|| failure("missing service"))?;
        if fs::canonicalize(parent)? != parent
            || fs::canonicalize(&self.root)? != self.root
            || stamp(&directory(parent)?, true)? != stamp(&self.catalog, true)?
            || stamp(&relative(&self.catalog, name, true)?, true)? != stamp(&self.service, true)?
            || stamp(
                &relative(&self.service, OsStr::new("service.json"), false)?,
                false,
            )? != self.original
            || stamp(&self.manifest, false)? != self.original
        {
            return Err(failure("changed terminal source"));
        }
        Ok(())
    }

    pub fn verify(&self) -> io::Result<()> {
        self.verify_names()?;
        let mut bytes = Vec::new();
        let mut buf = [0; 4096];
        loop {
            let n = self.manifest.seek_read(&mut buf, bytes.len() as u64)?;
            if n == 0 {
                break;
            }
            if bytes.len() + n > lasso_state::MAX_NATIVE_BYTES {
                return Err(failure("oversized terminal source"));
            }
            bytes.extend_from_slice(&buf[..n]);
        }
        let value = lasso_state::decode_bounded_json(&bytes)
            .map_err(|_| failure("invalid terminal declaration"))?;
        if value != self.expected {
            return Err(failure("changed terminal declaration"));
        }
        self.verify_names()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    struct Fixture {
        _temp: TempDir,
        root: PathBuf,
        path: PathBuf,
        value: Value,
    }
    impl Fixture {
        fn new() -> io::Result<Self> {
            let temp = tempfile::tempdir()?;
            let root = temp.path().canonicalize()?.join("demo");
            fs::create_dir(&root)?;
            let path = root.join("service.json");
            let value = json!({"id":"demo","name":"Demo"});
            fs::write(&path, value.to_string())?;
            Ok(Self {
                _temp: temp,
                root,
                path,
                value,
            })
        }
        fn capture(&self) -> io::Result<SourceBinding> {
            SourceBinding::capture(&self.root, &self.value)
        }
    }

    #[test]
    fn retained_source_allows_ordinary_reads_and_rejects_edits() -> io::Result<()> {
        let f = Fixture::new()?;
        let held = f.capture()?;
        held.verify()?;
        held.verify()?;
        assert!(SourceBinding::capture(&f.root, &json!({})).is_err());
        fs::write(&f.path, br#"{"id":"demo","name":"Edit"}"#)?;
        assert!(held.verify().is_err());
        assert!(f.capture().is_err());
        Ok(())
    }

    #[test]
    fn equal_bytes_do_not_replace_the_held_member_or_service_directory() -> io::Result<()> {
        let f = Fixture::new()?;
        let held = f.capture()?;
        fs::rename(&f.path, f.root.join("prior.json"))?;
        fs::write(&f.path, f.value.to_string())?;
        assert!(held.verify().is_err());
        let next = f.capture()?;
        fs::rename(&f.root, f.root.with_file_name("previous"))?;
        fs::create_dir(&f.root)?;
        fs::write(&f.path, f.value.to_string())?;
        assert!(next.verify().is_err());
        Ok(())
    }

    #[test]
    fn extra_link_and_oversized_or_ambiguous_json_refuse() -> io::Result<()> {
        let f = Fixture::new()?;
        let held = f.capture()?;
        let link = f.root.join("extra");
        fs::hard_link(&f.path, &link)?;
        assert!(held.verify().is_err());
        assert!(f.capture().is_err());
        fs::remove_file(link)?;
        fs::write(&f.path, br#"{"id":"demo","id":"demo","name":"Demo"}"#)?;
        assert!(f.capture().is_err());
        let mut bytes = f.value.to_string().into_bytes();
        bytes.resize(lasso_state::MAX_NATIVE_BYTES + 1, b' ');
        fs::write(&f.path, bytes)?;
        assert!(f.capture().is_err());
        Ok(())
    }

    #[test]
    fn junction_cannot_redirect_a_declaration() -> io::Result<()> {
        let f = Fixture::new()?;
        let held = f.capture()?;
        let parent = f.root.parent().unwrap();
        fs::rename(&f.root, parent.join("origin"))?;
        // Only fixed names inside this generated working directory.
        let command =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/cmd.exe");
        let result = std::process::Command::new(command)
            .current_dir(parent)
            .args(["/D", "/C", "mklink", "/J", "demo", "origin"])
            .output()?;
        assert!(result.status.success());
        assert!(held.verify().is_err());
        assert!(f.capture().is_err());
        fs::remove_dir(&f.root)?;
        assert!(parent.join("origin/service.json").is_file());
        Ok(())
    }
}
