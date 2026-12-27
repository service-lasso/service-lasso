//! Opaque launch-source custody. No Debug, serialization, paths or bytes in status.
use crate::failure;
use serde_json::Value;
use std::{
    ffi::CString,
    fs::{self, File, Metadata, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{FileExt, MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
};
pub struct SourceBinding {
    root: PathBuf,
    catalog: PathBuf,
    directory: File,
    catalog_directory: File,
    manifest: File,
    file_stamp: (u64, u64, i64, i64, i64, i64),
    expected: Value,
}
fn stamp(m: &Metadata) -> (u64, u64, i64, i64, i64, i64) {
    (
        m.dev(),
        m.ino(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}
fn directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}
fn relative(dir: &File, name: &std::ffi::OsStr, flags: i32) -> io::Result<File> {
    let name =
        CString::new(name.as_bytes()).map_err(|_| failure("invalid terminal source name"))?;
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | flags,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn named(held: &File, path: &Path, is_dir: bool) -> io::Result<()> {
    let current = fs::symlink_metadata(path)?;
    let original = held.metadata()?;
    if current.file_type().is_symlink()
        || current.is_dir() != is_dir
        || (!is_dir && (!current.is_file() || current.nlink() != 1))
        || current.dev() != original.dev()
        || current.ino() != original.ino()
    {
        return Err(failure("terminal source identity changed"));
    }
    Ok(())
}
impl SourceBinding {
    /// Capture only the declaration root used by the trusted native launcher.
    pub fn capture(root: &Path, expected: &Value) -> io::Result<Self> {
        if !root.is_absolute() || fs::canonicalize(root)? != root {
            return Err(failure("noncanonical terminal source"));
        }
        let catalog = root
            .parent()
            .ok_or_else(|| failure("missing terminal catalog"))?
            .to_owned();
        let catalog_directory = directory(&catalog)?;
        let name = root
            .file_name()
            .ok_or_else(|| failure("missing terminal source"))?;
        let directory = relative(&catalog_directory, name, libc::O_DIRECTORY)?;
        let manifest = relative(
            &directory,
            std::ffi::OsStr::new("service.json"),
            libc::O_NONBLOCK,
        )?;
        let held = manifest.metadata()?;
        if !held.is_file() || held.nlink() != 1 || held.len() > lasso_state::MAX_NATIVE_BYTES as u64
        {
            return Err(failure(
                "terminal declaration is not a bounded single-link file",
            ));
        }
        let file_stamp = stamp(&held);
        let result = Self {
            root: root.to_owned(),
            catalog,
            directory,
            catalog_directory,
            manifest,
            file_stamp,
            expected: expected.clone(),
        };
        result.verify()?;
        Ok(result)
    }
    pub fn verify(&self) -> io::Result<()> {
        if fs::canonicalize(&self.catalog)? != self.catalog
            || fs::canonicalize(&self.root)? != self.root
        {
            return Err(failure("terminal source redirected"));
        }
        named(&self.catalog_directory, &self.catalog, true)?;
        named(&self.directory, &self.root, true)?;
        let path = self.root.join("service.json");
        named(&self.manifest, &path, false)?;
        if stamp(&self.manifest.metadata()?) != self.file_stamp {
            return Err(failure("terminal declaration changed"));
        }
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = self.manifest.read_at(&mut buf, bytes.len() as u64)?;
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
            if bytes.len() > lasso_state::MAX_NATIVE_BYTES {
                return Err(failure("terminal declaration exceeds limit"));
            }
        }
        let value = lasso_state::decode_bounded_json(&bytes)
            .map_err(|_| failure("terminal declaration unavailable"))?;
        if value != self.expected || stamp(&self.manifest.metadata()?) != self.file_stamp {
            return Err(failure("terminal declaration changed"));
        }
        named(&self.manifest, &path, false)?;
        named(&self.directory, &self.root, true)?;
        named(&self.catalog_directory, &self.catalog, true)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> (tempfile::TempDir, PathBuf, Value) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("catalog/api");
        fs::create_dir_all(&dir).unwrap();
        let value = serde_json::json!({"id":"api","terminal":{"enabled":true}});
        fs::write(
            dir.join("service.json"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        (temp, dir, value)
    }
    #[test]
    fn unchanged_source_is_held_but_same_bytes_root_replacement_refuses() {
        let (_temp, root, value) = root();
        let held = SourceBinding::capture(&root, &value).unwrap();
        held.verify().unwrap();
        fs::rename(&root, root.with_file_name("retired")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("service.json"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        assert!(held.verify().is_err());
    }
    #[test]
    fn changed_or_redirected_manifest_never_inherits_launch_binding() {
        let (_temp, root, value) = root();
        let held = SourceBinding::capture(&root, &value).unwrap();
        fs::write(root.join("service.json"), b"{} ").unwrap();
        assert!(held.verify().is_err());
        fs::write(
            root.join("service.json"),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
        assert!(held.verify().is_err());
        let fresh = SourceBinding::capture(&root, &value).unwrap();
        let file = root.join("service.json");
        fs::rename(&file, root.join("old.json")).unwrap();
        std::os::unix::fs::symlink("old.json", &file).unwrap();
        assert!(fresh.verify().is_err());
        assert!(SourceBinding::capture(&root, &value).is_err());
    }
    #[test]
    fn fifo_source_refuses_before_waiting_for_a_peer() {
        let (_temp, root, value) = root();
        let file = root.join("service.json");
        fs::remove_file(&file).unwrap();
        let name = CString::new(file.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let source = root.clone();
        let worker = std::thread::spawn(move || {
            tx.send(SourceBinding::capture(&source, &value).is_err())
                .unwrap();
        });
        let observed = rx.recv_timeout(std::time::Duration::from_millis(500));
        if observed.is_err() {
            // Release an old blocking implementation before reporting its red result.
            let peer = OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&file)
                .unwrap();
            worker.join().unwrap();
            drop(peer);
            panic!("source capture blocked on FIFO");
        }
        assert!(observed.unwrap());
        worker.join().unwrap();
    }

    #[test]
    fn directory_socket_and_hardlinked_source_files_are_refused() {
        for kind in ["directory", "socket", "hardlink"] {
            let (_temp, root, value) = root();
            let file = root.join("service.json");
            let _socket = match kind {
                "directory" => {
                    fs::remove_file(&file).unwrap();
                    fs::create_dir(&file).unwrap();
                    None
                }
                "socket" => {
                    fs::remove_file(&file).unwrap();
                    Some(std::os::unix::net::UnixListener::bind(&file).unwrap())
                }
                _ => {
                    fs::hard_link(&file, root.join("alias")).unwrap();
                    None
                }
            };
            assert!(SourceBinding::capture(&root, &value).is_err());
        }
    }
}
