use crate::{Error, MAX_BYTES, Result};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
#[cfg(windows)]
use cap_std::fs::MetadataExt as _;
use cap_std::{
    ambient_authority,
    fs::{Dir, Metadata, OpenOptions},
};
use std::{
    io::{Read, Write},
    path::{Component, Path},
};

pub(crate) fn root(path: &Path) -> Result<Dir> {
    let dir = traverse(path)?;
    owner(&dir.try_clone()?.into_std_file())?;
    Ok(dir)
}

pub(crate) fn traverse(path: &Path) -> Result<Dir> {
    traverse_namespace(path, false)
}

// Canonical catalog identity only. Workspaces retain ordinary Disk-only input.
pub(crate) fn catalog_root(path: &Path) -> Result<Dir> {
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = path.components().next()
        && let std::path::Prefix::VerbatimDisk(drive) = prefix.kind()
    {
        let mut parts = path.components();
        parts.next();
        if !drive.is_ascii_alphabetic() || parts.next() != Some(Component::RootDir) {
            return Err(Error::UnsafePath);
        }
        let mut ordinary = std::path::PathBuf::from(format!("{}:\\", char::from(drive)));
        for part in parts {
            let Component::Normal(name) = part else {
                return Err(Error::UnsafePath);
            };
            let text = name.to_str().ok_or(Error::UnsafePath)?;
            let stem = text
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end_matches(' ')
                .to_ascii_uppercase();
            if text.ends_with('.')
                || text.ends_with(' ')
                || text.contains(['/', '\\', ':'])
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
                || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.len() == 4
                    && stem.as_bytes()[3].is_ascii_digit())
            {
                return Err(Error::UnsafePath);
            }
            ordinary.push(name);
        }
        let exact = traverse_namespace(path, true)?;
        let selected = traverse(&ordinary)?;
        if !same(&exact.dir_metadata()?, &selected.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        return Ok(exact);
    }
    traverse(path)
}

fn traverse_namespace(path: &Path, canonical_catalog: bool) -> Result<Dir> {
    if !path.is_absolute() || canonical_catalog && !cfg!(windows) {
        return Err(Error::UnsafePath);
    }
    let mut anchor = std::path::PathBuf::new();
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                #[cfg(windows)]
                if !matches!(prefix.kind(), std::path::Prefix::Disk(_))
                    && !(canonical_catalog
                        && matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_)))
                {
                    return Err(Error::UnsafePath);
                }
                anchor.push(prefix.as_os_str());
            }
            Component::RootDir => anchor.push(component.as_os_str()),
            Component::Normal(name) => names.push(name),
            _ => return Err(Error::UnsafePath),
        }
    }
    let mut dir = Dir::open_ambient_dir(anchor, ambient_authority())?;
    for name in names {
        dir = dir.open_dir_nofollow(name).map_err(|_| Error::UnsafePath)?;
    }
    Ok(dir)
}

pub(crate) fn create_private(path: &Path) -> Result<()> {
    let parent = traverse(path.parent().ok_or(Error::UnsafePath)?)?;
    let name = path.file_name().ok_or(Error::UnsafePath)?;
    let held = new_directory(&parent, name)?;
    owner(&held.try_clone()?.into_std_file())?;
    sync_dir(&parent)
}

pub(crate) fn new_directory(parent: &Dir, name: &std::ffi::OsStr) -> Result<Dir> {
    #[cfg(windows)]
    {
        Ok(Dir::from_std_file(crate::windows::create(
            &parent.try_clone()?.into_std_file(),
            name,
            true,
        )?))
    }
    #[cfg(unix)]
    {
        parent.create_dir(name)?;
        let held = parent.open_dir_nofollow(name)?;
        secure_new(&held.open(".")?.into_std())?;
        sync_dir(parent)?;
        Ok(held)
    }
}

pub(crate) fn child(dir: &Dir, name: &str, create: bool) -> Result<Dir> {
    let existing = || {
        dir.open_dir_nofollow(name).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::Io(e)
            } else {
                Error::UnsafePath
            }
        })
    };
    let child = if create {
        match new_directory(dir, name.as_ref()) {
            Ok(child) => child,
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => existing()?,
            Err(e) => return Err(e),
        }
    } else {
        existing()?
    };
    owner(&child.try_clone()?.into_std_file())?;
    Ok(child)
}

pub(crate) fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && name != "."
        && name != ".."
}

pub(crate) fn regular(meta: &Metadata) -> bool {
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        meta.nlink() == 1
    }
    #[cfg(windows)]
    {
        meta.file_attributes() & 0x400 == 0 && meta.nlink() == 1
    }
}

pub(crate) fn same(a: &Metadata, b: &Metadata) -> bool {
    #[cfg(unix)]
    {
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(windows)]
    {
        a.dev() == b.dev() && a.ino() == b.ino()
    }
}

pub(crate) fn open(dir: &Dir, name: &str, create: bool) -> Result<cap_std::fs::File> {
    open_mode(dir, name, create, create)
}
pub(crate) fn open_existing_write(dir: &Dir, name: &str) -> Result<cap_std::fs::File> {
    open_mode(dir, name, false, true)
}
fn open_mode(dir: &Dir, name: &str, create: bool, write: bool) -> Result<cap_std::fs::File> {
    if !safe_name(name) {
        return Err(Error::UnsafePath);
    }
    if let Ok(meta) = dir.symlink_metadata(name)
        && !regular(&meta)
    {
        return Err(Error::UnsafePath);
    }
    let existing = || {
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(write)
            .follow(FollowSymlinks::No)
            .nonblock(true);
        dir.open_with(name, &options).map_err(Error::Io)
    };
    let file = if create {
        match new_file(dir, name) {
            Ok(file) => file,
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => existing()?,
            Err(e) => return Err(e),
        }
    } else {
        existing()?
    };
    let meta = file.metadata()?;
    if !regular(&meta) || !same(&meta, &dir.symlink_metadata(name)?) {
        return Err(Error::UnsafePath);
    }
    owner(&file.try_clone()?.into_std())?;
    Ok(file)
}

pub(crate) fn read(dir: &Dir, name: &str) -> Result<Option<Vec<u8>>> {
    read_checked(dir, name, false)
}
pub(crate) fn read_private(dir: &Dir, name: &str) -> Result<Option<Vec<u8>>> {
    read_checked(dir, name, true)
}
fn read_checked(dir: &Dir, name: &str, private: bool) -> Result<Option<Vec<u8>>> {
    let mut file = match open(dir, name, false) {
        Ok(f) => f,
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if private {
        private_owner(&file.try_clone()?.into_std())?;
    }
    if file.metadata()?.len() > MAX_BYTES as u64 {
        return Err(Error::Oversized);
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::Oversized);
    }
    if !same(&file.metadata()?, &dir.symlink_metadata(name)?) {
        return Err(Error::UnsafePath);
    }
    Ok(Some(bytes))
}

pub(crate) fn write_new(dir: &Dir, name: &str, bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Oversized);
    }
    let mut file = new_file(dir, name)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    sync_dir(dir)
}

#[cfg(windows)]
pub(crate) fn stage_journal(
    dir: &Dir,
    bytes: &[u8],
    partial: impl FnOnce(),
) -> Result<std::fs::File> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Oversized);
    }
    let mut file = crate::windows::create_journal_candidate(&dir.try_clone()?.into_std_file())?;
    let split = bytes.len() / 2;
    file.write_all(&bytes[..split])?;
    partial();
    file.write_all(&bytes[split..])?;
    file.sync_all()?;
    Ok(file)
}

#[cfg(windows)]
pub(crate) fn publish_held_journal(dir: &Dir, candidate: &std::fs::File) -> Result<()> {
    crate::windows::publish_journal(&dir.try_clone()?.into_std_file(), candidate)
}

// Publish the staged journal without replacing an unexpected existing entry.
#[cfg(target_os = "linux")]
pub(crate) fn publish_journal(dir: &Dir) -> Result<()> {
    use std::os::fd::AsRawFd;
    let directory = dir.try_clone()?.into_std_file();
    let result = unsafe {
        libc::renameat2(
            directory.as_raw_fd(),
            c"candidate.json".as_ptr(),
            directory.as_raw_fd(),
            c"journal.json".as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    sync_dir(dir)
}

pub(crate) fn remove(dir: &Dir, name: &str) -> Result<()> {
    match dir.symlink_metadata(name) {
        Ok(meta) if regular(&meta) => dir.remove_file(name)?,
        Ok(_) => return Err(Error::UnsafePath),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    sync_dir(dir)
}

pub(crate) fn sync_dir(dir: &Dir) -> Result<()> {
    #[cfg(unix)]
    {
        dir.open(".")?.sync_all()?;
    }
    // Windows file contents are FlushFileBuffers'ed before atomic replacement.
    // Directory handles do not support FlushFileBuffers on all Windows filesystems.
    #[cfg(windows)]
    {
        let _ = dir;
    }
    Ok(())
}

pub(crate) fn owner(file: &std::fs::File) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
            return Err(Error::Owner);
        }
    }
    #[cfg(windows)]
    {
        windows_owner(file)?;
    }
    Ok(())
}

#[cfg(unix)]
fn secure_new(file: &std::fs::File) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(std::fs::Permissions::from_mode(
        if file.metadata()?.is_dir() {
            0o700
        } else {
            0o600
        },
    ))?;
    Ok(())
}
#[cfg(windows)]
fn windows_owner(file: &std::fs::File) -> Result<()> {
    crate::windows::validate(file)
}

pub(crate) fn new_file(dir: &Dir, name: &str) -> Result<cap_std::fs::File> {
    if !safe_name(name) {
        return Err(Error::UnsafePath);
    }
    #[cfg(windows)]
    {
        Ok(cap_std::fs::File::from_std(crate::windows::create(
            &dir.try_clone()?.into_std_file(),
            name.as_ref(),
            false,
        )?))
    }
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .follow(FollowSymlinks::No);
        Ok(dir.open_with(name, &options)?)
    }
}

pub(crate) fn private_owner(file: &std::fs::File) -> Result<()> {
    owner(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata()?.mode() & 0o077 != 0 {
            return Err(Error::Owner);
        }
    }
    #[cfg(windows)]
    crate::windows::validate_private(file)?;
    Ok(())
}

pub(crate) fn hash_identity(hash: &mut sha2::Sha256, meta: &Metadata) {
    use sha2::Digest;
    hash.update(meta.dev().to_le_bytes());
    hash.update(meta.ino().to_le_bytes());
}
