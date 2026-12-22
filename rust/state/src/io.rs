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
    owner(&dir.try_clone()?.into_std_file())?;
    Ok(dir)
}

pub(crate) fn child(dir: &Dir, name: &str, create: bool) -> Result<Dir> {
    if create {
        match dir.create_dir(name) {
            Ok(()) => {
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
        .create(create)
        .follow(FollowSymlinks::No)
        .nonblock(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = dir.open_with(name, &options)?;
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

#[cfg(windows)]
fn windows_owner(file: &std::fs::File) -> Result<()> {
    use std::{os::windows::io::AsRawHandle, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut sid = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        if GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut sid,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        ) != 0
        {
            return Err(Error::Owner);
        }
        let mut token = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            LocalFree(descriptor);
            return Err(Error::Owner);
        }
        let mut length = 0;
        GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut length);
        let mut storage = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            storage.as_mut_ptr().cast(),
            length,
            &mut length,
        ) != 0
            && EqualSid(sid, (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid) != 0;
        CloseHandle(token);
        LocalFree(descriptor);
        if !ok {
            return Err(Error::Owner);
        }
    }
    Ok(())
}
