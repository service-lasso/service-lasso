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

fn traverse(path: &Path) -> Result<Dir> {
    if !path.is_absolute() {
        return Err(Error::UnsafePath);
    }
    let mut anchor = std::path::PathBuf::new();
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                #[cfg(windows)]
                if !matches!(prefix.kind(), std::path::Prefix::Disk(_)) {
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
    parent.create_dir(name)?;
    let held = parent.open_dir_nofollow(name)?;
    secure_new(&directory_file(&held)?)?;
    owner(&held.try_clone()?.into_std_file())?;
    sync_dir(&parent)
}

pub(crate) fn child(dir: &Dir, name: &str, create: bool) -> Result<Dir> {
    let mut created = false;
    if create {
        match dir.create_dir(name) {
            Ok(()) => {
                created = true;
                #[cfg(unix)]
                {
                    use cap_std::fs::PermissionsExt;
                    dir.set_permissions(name, cap_std::fs::Permissions::from_mode(0o700))?;
                }
                sync_dir(dir)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let child = dir.open_dir_nofollow(name).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Error::Io(e)
        } else {
            Error::UnsafePath
        }
    })?;
    if created {
        secure_new(&directory_file(&child)?)?;
    }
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
    if !safe_name(name) {
        return Err(Error::UnsafePath);
    }
    if let Ok(meta) = dir.symlink_metadata(name) {
        if !regular(&meta) {
            return Err(Error::UnsafePath);
        }
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(create)
        .create_new(create)
        .follow(FollowSymlinks::No)
        .nonblock(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let (file, created) = match dir.open_with(name, &options) {
        Ok(file) => (file, create),
        Err(e) if create && e.kind() == std::io::ErrorKind::AlreadyExists => {
            options.create_new(false);
            (dir.open_with(name, &options)?, false)
        }
        Err(e) => return Err(e.into()),
    };
    if created {
        secure_new(&file.try_clone()?.into_std())?;
    }
    let meta = file.metadata()?;
    if !regular(&meta) || !same(&meta, &dir.symlink_metadata(name)?) {
        return Err(Error::UnsafePath);
    }
    owner(&file.try_clone()?.into_std())?;
    Ok(file)
}

pub(crate) fn read(dir: &Dir, name: &str) -> Result<Option<Vec<u8>>> {
    let mut file = match open(dir, name, false) {
        Ok(f) => f,
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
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
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = dir.open_with(name, &options)?;
    secure_new(&file.try_clone()?.into_std())?;
    file.write_all(bytes)?;
    file.sync_all()?;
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

fn secure_new(file: &std::fs::File) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(
            if file.metadata()?.is_dir() {
                0o700
            } else {
                0o600
            },
        ))?;
    }
    #[cfg(windows)]
    {
        crate::windows::secure_new(file)?;
    }
    Ok(())
}
#[cfg(windows)]
fn windows_owner(file: &std::fs::File) -> Result<()> {
    crate::windows::validate(file)
}

fn directory_file(dir: &Dir) -> Result<std::fs::File> {
    #[cfg(unix)]
    {
        Ok(dir.open(".")?.into_std())
    }
    #[cfg(windows)]
    {
        Ok(dir.try_clone()?.into_std_file())
    }
}
