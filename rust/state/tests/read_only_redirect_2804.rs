//! Generated-only observation of the legacy native-marker refusal baseline.
//! Not a product classifier or an arbitration primitive.
use std::{fs::{self, File, OpenOptions}, io, path::{Path, PathBuf}};

fn root_handle(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY);
    }
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE};
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_dir() { return Err(io::Error::other("not-directory")); }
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
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let mut row = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), row.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let row = unsafe { row.assume_init() };
    if row.dwFileAttributes & 0x400 != 0 || row.dwFileAttributes & 0x10 == 0
        || (row.nFileIndexHigh == 0 && row.nFileIndexLow == 0) {
        return Err(io::Error::other("identity"));
    }
    Ok((row.dwVolumeSerialNumber.into(), row.nFileIndexHigh.into(), row.nFileIndexLow.into()))
}

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
fn redirected(value: &fs::Metadata) -> bool {
    if value.file_type().is_symlink() { return true; }
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if value.file_attributes() & 0x400 != 0 { return true; }
    }
    false
}
fn observe(root: &Path) -> io::Result<bool> {
    let held = root_handle(root)?;
    let expected = identity(&held)?;
    let namespace = root.join(".service-lasso");
    let allowed = match metadata(&namespace)? {
        None => true,
        Some(value) if redirected(&value) || !value.is_dir() => false,
        Some(_) => {
            let mut allowed = true;
            for name in ["native-state", "native-instance.json", "native-instance.pending.json"] {
                if metadata(&namespace.join(name))?.is_some() { allowed = false; }
            }
            allowed
        }
    };
    if identity(&held)? != expected || identity(&root_handle(root)?)? != expected {
        return Err(io::Error::other("changed-root"));
    }
    Ok(allowed)
}

// Record generated tree names, types, bytes and selected metadata; access
// times are excluded. This is not a security descriptor or concurrent-writer claim.
#[cfg(unix)]
fn stamp(info: &fs::Metadata) -> (u64, u64, u64, u64, i64, i64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    (info.dev(), info.ino(), info.mode().into(), info.len(), info.mtime(), info.mtime_nsec(), info.ctime(), info.ctime_nsec())
}
#[cfg(windows)]
fn stamp(info: &fs::Metadata) -> (u64, u64, u64, u64, i64, i64, i64, i64) {
    use std::os::windows::fs::MetadataExt;
    (0, 0, info.file_attributes().into(), info.len(), info.last_write_time() as i64, 0, info.creation_time() as i64, 0)
}
type Row = (PathBuf, u8, Vec<u8>, (u64, u64, u64, u64, i64, i64, i64, i64));
fn snapshot(root: &Path) -> io::Result<Vec<Row>> {
    fn visit(root: &Path, path: &Path, rows: &mut Vec<Row>) -> io::Result<()> {
        let info = fs::symlink_metadata(path)?;
        let relative = path.strip_prefix(root).map_err(io::Error::other)?.to_path_buf();
        if redirected(&info) {
            rows.push((relative, 3, fs::read_link(path)?.as_os_str().as_encoded_bytes().to_vec(), stamp(&info)));
        } else if info.is_dir() {
            rows.push((relative, 1, vec![], stamp(&info)));
            for entry in fs::read_dir(path)? { visit(root, &entry?.path(), rows)?; }
        } else if info.is_file() {
            if info.len() > 1024 * 1024 { return Err(io::Error::other("limit")); }
            rows.push((relative, 2, fs::read(path)?, stamp(&info)));
        } else { return Err(io::Error::other("type")); }
        if rows.len() > 128 { return Err(io::Error::other("limit")); }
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
    if observe(root)? != expected || snapshot(root)? != before || identity(&held)? != id
        || identity(&root_handle(root)?)? != id { return Err(io::Error::other("changed")); }
    Ok(())
}

#[test]
fn generated_read_only_marker_baseline() -> io::Result<()> {
    let base = tempfile::tempdir()?;
    let absent = base.path().join("absent");
    if observe(&absent).is_ok() || absent.exists() { return Err(io::Error::other("absent")); }
    let empty = base.path().join("empty"); fs::create_dir(&empty)?; unchanged(&empty, true)?;
    let legacy = base.path().join("legacy"); fs::create_dir(&legacy)?;
    fs::create_dir(legacy.join(".service-lasso"))?;
    fs::write(legacy.join(".service-lasso/workspace-authority.json"), b"generated")?;
    unchanged(&legacy, true)?;
    let native = base.path().join("native");
    drop(lasso_state::create_private_workspace(&native).map_err(io::Error::other)?);
    unchanged(&native, false)?;
    for (index, marker) in ["native-state", "native-instance.json", "native-instance.pending.json"].iter().enumerate() {
        let root = base.path().join(format!("marker-{index}")); fs::create_dir(&root)?;
        fs::create_dir(root.join(".service-lasso"))?;
        fs::write(root.join(".service-lasso").join(marker), b"malformed-generated")?;
        unchanged(&root, false)?;
    }
    let partial = base.path().join("partial"); fs::create_dir(&partial)?;
    fs::write(partial.join(".service-lasso"), b"generated")?;
    unchanged(&partial, false)?;
    #[cfg(unix)] {
        use std::os::unix::fs::symlink;
        let redirected = base.path().join("redirected"); fs::create_dir(&redirected)?;
        symlink(&legacy, redirected.join(".service-lasso"))?;
        unchanged(&redirected, false)?;
        let dangling = base.path().join("dangling"); fs::create_dir(&dangling)?;
        fs::create_dir(dangling.join(".service-lasso"))?;
        symlink(base.path().join("missing"), dangling.join(".service-lasso/native-state"))?;
        unchanged(&dangling, false)?;
        use std::io::{Read, Seek, SeekFrom};
        use std::os::unix::fs::PermissionsExt;
        let unreadable = base.path().join("unreadable"); fs::create_dir(&unreadable)?;
        fs::write(unreadable.join("sentinel"), b"generated")?;
        let held_root = root_handle(&unreadable)?;
        let mut held_file = File::open(unreadable.join("sentinel"))?;
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o0))?;
        let _restore = RestoreMode(unreadable.clone());
        let before = stamp(&fs::symlink_metadata(&unreadable)?);
        let id = identity(&held_root)?;
        let result = observe(&unreadable);
        let after = stamp(&fs::symlink_metadata(&unreadable)?);
        let mut content = Vec::new(); held_file.seek(SeekFrom::Start(0))?; held_file.read_to_end(&mut content)?;
        if before != after || identity(&held_root)? != id || content != b"generated" {
            return Err(io::Error::other("unreadable-changed"));
        }
        if result.is_ok() { println!("unreadable-control=unsupported"); }
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn generated_windows_redirect_control() -> io::Result<()> {
    use std::os::windows::fs::symlink_dir;
    let base = tempfile::tempdir()?;
    let root = base.path().join("root");
    let target = base.path().join("target");
    fs::create_dir(&root)?;
    fs::create_dir(&target)?;
    fs::write(target.join("sentinel"), b"generated")?;
    let held = root_handle(&root)?;
    let root_id = identity(&held)?;
    let target_before = snapshot(&target)?;
    let root_before = snapshot(&root)?;
    let link = root.join(".service-lasso");
    if symlink_dir(&target, &link).is_err() {
        if metadata(&link)?.is_some() || snapshot(&root)? != root_before || snapshot(&target)? != target_before
            || identity(&held)? != root_id || identity(&root_handle(&root)?)? != root_id {
            return Err(io::Error::other("creation-uncertain"));
        }
        println!("\nWINDOWS_REDIRECT=unavailable");
        return Ok(());
    }
    unchanged(&root, false)?;
    if snapshot(&target)? != target_before || identity(&held)? != root_id
        || identity(&root_handle(&root)?)? != root_id {
        return Err(io::Error::other("redirect-changed"));
    }
    println!("\nWINDOWS_REDIRECT=observed");
    Ok(())
}
