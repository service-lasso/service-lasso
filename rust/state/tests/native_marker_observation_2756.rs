//! Generated-only tests of the unwired native-marker observation.
//! Not a product classifier or an arbitration primitive.
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

fn generated_dir(path: impl AsRef<Path>) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(windows)]
    {
        use std::{os::windows::ffi::OsStrExt, os::windows::io::AsRawHandle, ptr};
        use windows_sys::Win32::{
            Foundation::LocalFree,
            Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            Security::{
                DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, SECURITY_ATTRIBUTES,
            },
            Storage::FileSystem::CreateDirectoryW,
        };
        let path = path.as_ref();
        let parent = path.parent().ok_or_else(|| io::Error::other("parent"))?;
        let held = root_handle(parent)?;
        let parent_id = identity(&held)?;
        let _ = observe(parent)?;
        if identity(&root_handle(parent)?)? != parent_id {
            return Err(io::Error::other("parent-changed"));
        }
        let mut owner = ptr::null_mut();
        let mut dacl = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        let status = unsafe {
            GetSecurityInfo(
                held.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 || owner.is_null() || dacl.is_null() || descriptor.is_null() {
            if !descriptor.is_null() {
                unsafe {
                    LocalFree(descriptor);
                }
            }
            return Err(io::Error::other("descriptor"));
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let created = unsafe { CreateDirectoryW(name.as_ptr(), &attributes) };
        let create_error = if created == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        let freed = unsafe { LocalFree(descriptor) };
        if !freed.is_null() {
            return Err(io::Error::other("descriptor-release"));
        }
        if let Some(error) = create_error {
            return Err(error);
        }
        let child = root_handle(path)?;
        let child_id = identity(&child)?;
        if !observe(path)?
            || identity(&root_handle(path)?)? != child_id
            || identity(&held)? != parent_id
            || identity(&root_handle(parent)?)? != parent_id
        {
            return Err(io::Error::other("generated-identity"));
        }
        Ok(())
    }
}

fn root_handle(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        };
        options
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_dir() {
        return Err(io::Error::other("not-directory"));
    }
    Ok(file)
}

#[cfg(unix)]
fn identity(file: &File) -> io::Result<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    Ok((m.dev(), m.ino(), 0))
}
#[cfg(windows)]
fn identity(file: &File) -> io::Result<(u64, u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut row = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), row.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let row = unsafe { row.assume_init() };
    if row.dwFileAttributes & 0x400 != 0
        || row.dwFileAttributes & 0x10 == 0
        || (row.nFileIndexHigh == 0 && row.nFileIndexLow == 0)
    {
        return Err(io::Error::other("identity"));
    }
    Ok((
        row.dwVolumeSerialNumber.into(),
        row.nFileIndexHigh.into(),
        row.nFileIndexLow.into(),
    ))
}

fn redirected(value: &fs::Metadata) -> bool {
    if value.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if value.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}
fn observe(root: &Path) -> io::Result<bool> {
    use lasso_state::NativeMarkerObservation;
    match lasso_state::observe_native_markers(root).map_err(io::Error::other)? {
        NativeMarkerObservation::NativeMarkerPresent => Ok(false),
        NativeMarkerObservation::NoNativeMarkerObserved => Ok(true),
    }
}

// Record generated tree names, types, bytes and selected metadata; access
// times are excluded. This is not a security descriptor or concurrent-writer claim.
#[cfg(unix)]
fn stamp(info: &fs::Metadata) -> (u64, u64, u64, u64, i64, i64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (
        info.dev(),
        info.ino(),
        info.mode().into(),
        info.len(),
        info.mtime(),
        info.mtime_nsec(),
        info.ctime(),
        info.ctime_nsec(),
    )
}
#[cfg(windows)]
fn stamp(info: &fs::Metadata) -> (u64, u64, u64, u64, i64, i64, i64, i64) {
    use std::os::windows::fs::MetadataExt;
    (
        0,
        0,
        info.file_attributes().into(),
        info.len(),
        info.last_write_time() as i64,
        0,
        info.creation_time() as i64,
        0,
    )
}
type Row = (
    PathBuf,
    u8,
    Vec<u8>,
    (u64, u64, u64, u64, i64, i64, i64, i64),
);
fn snapshot(root: &Path) -> io::Result<Vec<Row>> {
    fn visit(root: &Path, path: &Path, rows: &mut Vec<Row>) -> io::Result<()> {
        let info = fs::symlink_metadata(path)?;
        let relative = path
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .to_path_buf();
        if redirected(&info) {
            rows.push((
                relative,
                3,
                fs::read_link(path)?.as_os_str().as_encoded_bytes().to_vec(),
                stamp(&info),
            ));
        } else if info.is_dir() {
            rows.push((relative, 1, vec![], stamp(&info)));
            for entry in fs::read_dir(path)? {
                visit(root, &entry?.path(), rows)?;
            }
        } else if info.is_file() {
            if info.len() > 1024 * 1024 {
                return Err(io::Error::other("limit"));
            }
            rows.push((relative, 2, fs::read(path)?, stamp(&info)));
        } else {
            return Err(io::Error::other("type"));
        }
        if rows.len() > 128 {
            return Err(io::Error::other("limit"));
        }
        Ok(())
    }
    let mut rows = Vec::new();
    visit(root, root, &mut rows)?;
    rows.sort();
    Ok(rows)
}
#[cfg(unix)]
struct RestoreMode(PathBuf);
#[cfg(unix)]
impl Drop for RestoreMode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
    }
}
fn unchanged(root: &Path, expected: bool) -> io::Result<()> {
    let held = root_handle(root)?;
    let id = identity(&held)?;
    let before = snapshot(root)?;
    if observe(root)? != expected
        || snapshot(root)? != before
        || identity(&held)? != id
        || identity(&root_handle(root)?)? != id
    {
        return Err(io::Error::other("changed"));
    }
    Ok(())
}

// A live native lease may prevent reading its lock file on Windows. This checks
// marker observation and held/named root identity only, not live-tree bytes.
fn live_marker(root: &Path, expected: bool) -> io::Result<()> {
    let held = root_handle(root)?;
    let id = identity(&held)?;
    if observe(root)? != expected || identity(&held)? != id || identity(&root_handle(root)?)? != id
    {
        return Err(io::Error::other("live-marker-changed"));
    }
    Ok(())
}

fn unchanged_error(root: &Path) -> io::Result<()> {
    let held = root_handle(root)?;
    let id = identity(&held)?;
    let before = snapshot(root)?;
    if observe(root).is_ok()
        || snapshot(root)? != before
        || identity(&held)? != id
        || identity(&root_handle(root)?)? != id
    {
        return Err(io::Error::other("changed"));
    }
    Ok(())
}

#[test]
fn generated_product_marker_observation() -> io::Result<()> {
    let temporary = tempfile::tempdir()?;
    let base = temporary.path().join("private-parent");
    eprintln!("MARKER_2756_STAGE=private-parent");
    let _parent = lasso_state::create_private_workspace(&base).map_err(io::Error::other)?;
    #[cfg(windows)]
    let (parent_held, parent_id) = {
        let held = root_handle(&base)?;
        let id = identity(&held)?;
        if observe(&base)? || identity(&root_handle(&base)?)? != id {
            return Err(io::Error::other("parent-validation"));
        }
        (held, id)
    };
    eprintln!("MARKER_2756_STAGE=absent");
    let absent = base.join("absent");
    if observe(&absent).is_ok() || absent.exists() {
        return Err(io::Error::other("absent"));
    }
    eprintln!("MARKER_2756_STAGE=empty");
    let empty = base.join("empty");
    generated_dir(&empty)?;
    unchanged(&empty, true)?;
    let before_existing = snapshot(&empty)?;
    if generated_dir(&empty).is_ok() || snapshot(&empty)? != before_existing {
        return Err(io::Error::other("existing-child-changed"));
    }
    eprintln!("MARKER_2756_STAGE=legacy");
    let legacy = base.join("legacy");
    generated_dir(&legacy)?;
    generated_dir(legacy.join(".service-lasso"))?;
    fs::write(
        legacy.join(".service-lasso/workspace-authority.json"),
        b"generated",
    )?;
    unchanged(&legacy, true)?;
    eprintln!("MARKER_2756_STAGE=native");
    let native = base.join("native");
    let live = lasso_state::create_private_workspace(&native).map_err(io::Error::other)?;
    eprintln!("MARKER_2756_STAGE=native-live");
    live_marker(&native, false)?;
    drop(live);
    eprintln!("MARKER_2756_STAGE=native-closed");
    unchanged(&native, false)?;
    for (index, marker) in [
        "native-state",
        "native-instance.json",
        "native-instance.pending.json",
    ]
    .iter()
    .enumerate()
    {
        eprintln!("MARKER_2756_STAGE=marker-{index}");
        let root = base.join(format!("marker-{index}"));
        generated_dir(&root)?;
        generated_dir(root.join(".service-lasso"))?;
        fs::write(
            root.join(".service-lasso").join(marker),
            b"malformed-generated",
        )?;
        unchanged(&root, false)?;
    }
    eprintln!("MARKER_2756_STAGE=partial");
    let partial = base.join("partial");
    generated_dir(&partial)?;
    fs::write(partial.join(".service-lasso"), b"generated")?;
    unchanged_error(&partial)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let redirected = base.join("redirected");
        generated_dir(&redirected)?;
        symlink(&legacy, redirected.join(".service-lasso"))?;
        unchanged_error(&redirected)?;
        let dangling = base.join("dangling");
        generated_dir(&dangling)?;
        generated_dir(dangling.join(".service-lasso"))?;
        symlink(
            base.join("missing"),
            dangling.join(".service-lasso/native-state"),
        )?;
        unchanged(&dangling, false)?;
        use std::io::{Read, Seek, SeekFrom};
        use std::os::unix::fs::PermissionsExt;
        let unreadable = base.join("unreadable");
        generated_dir(&unreadable)?;
        fs::write(unreadable.join("sentinel"), b"generated")?;
        let held_root = root_handle(&unreadable)?;
        let mut held_file = File::open(unreadable.join("sentinel"))?;
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o0))?;
        let _restore = RestoreMode(unreadable.clone());
        let before = stamp(&fs::symlink_metadata(&unreadable)?);
        let id = identity(&held_root)?;
        let result = observe(&unreadable);
        let after = stamp(&fs::symlink_metadata(&unreadable)?);
        let mut content = Vec::new();
        held_file.seek(SeekFrom::Start(0))?;
        held_file.read_to_end(&mut content)?;
        if before != after || identity(&held_root)? != id || content != b"generated" {
            return Err(io::Error::other("unreadable-changed"));
        }
        if result.is_ok() {
            println!("unreadable-control=unsupported");
        }
    }
    #[cfg(windows)]
    if identity(&parent_held)? != parent_id || identity(&root_handle(&base)?)? != parent_id {
        return Err(io::Error::other("parent-changed"));
    }
    Ok(())
}
