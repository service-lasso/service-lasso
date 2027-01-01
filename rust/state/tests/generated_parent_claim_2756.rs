//! Generated Linux-only advisory-parent interference observation, no admission.
#![cfg(target_os = "linux")]
use fs2::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

fn parent(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}
fn wait(child: &mut Child) -> io::Result<std::process::ExitStatus> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            return if Instant::now() < end {
                Ok(status)
            } else {
                Err(io::Error::other("child timeout"))
            };
        }
        if Instant::now() >= end {
            return Err(io::Error::other("child timeout"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            if wait(&mut self.0).is_err() {
                eprintln!("generated child cleanup unverified");
            }
        }
    }
}
#[test]
#[ignore = "only the exclusive generated parent control invokes this child"]
fn parent_child() {
    let root = std::env::var_os("LASSO_2756_PARENT").unwrap();
    let name = std::env::var("LASSO_2756_NAME").unwrap();
    assert!(name == "workspace-a" || name == "workspace-b");
    let root = Path::new(&root);
    assert!(!root.join(name).exists());
    let fd = parent(root).unwrap();
    match std::env::var("LASSO_2756_PARENT_MODE").unwrap().as_str() {
        "busy" => assert!(
            matches!(FileExt::try_lock_exclusive(&fd),Err(error) if error.kind()==io::ErrorKind::WouldBlock)
        ),
        "free" => {
            FileExt::try_lock_exclusive(&fd).unwrap();
            FileExt::unlock(&fd).unwrap();
        }
        _ => panic!("invalid generated mode"),
    }
}
fn child(root: &Path, name: &str, mode: &str) -> Owned {
    Owned(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "parent_child", "--ignored", "--nocapture"])
            .env("LASSO_2756_PARENT", root)
            .env("LASSO_2756_NAME", name)
            .env("LASSO_2756_PARENT_MODE", mode)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}
fn snapshot(fd: &File) -> (u64, u64, u32, u32, u32, i64, i64, i64, i64) {
    let m = fd.metadata().unwrap();
    (
        m.dev(),
        m.ino(),
        m.mode(),
        m.uid(),
        m.gid(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}
#[test]
fn generated_parent_serializes_distinct_names_without_writes() {
    let temp = tempfile::tempdir().unwrap().keep();
    let root = temp.join("parent");
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o775)).unwrap();
    let first = parent(&root).unwrap();
    let second = parent(&root).unwrap();
    let before = snapshot(&first);
    assert_ne!(before.1, 0);
    assert_eq!(before.3, unsafe { libc::geteuid() });
    assert_eq!(before.2 & 0o777, 0o775);
    let named = fs::symlink_metadata(&root).unwrap();
    assert!(named.is_dir());
    assert_eq!((named.dev(), named.ino()), (before.0, before.1));
    assert_eq!(snapshot(&second), before);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    FileExt::try_lock_exclusive(&first).unwrap();
    assert!(
        matches!(FileExt::try_lock_exclusive(&second),Err(error) if error.kind()==io::ErrorKind::WouldBlock)
    );
    for name in ["workspace-a", "workspace-b"] {
        let mut probe = child(&root, name, "busy");
        assert!(wait(&mut probe.0).unwrap().success());
        assert!(!root.join(name).exists());
    }
    FileExt::unlock(&first).unwrap();
    for name in ["workspace-a", "workspace-b"] {
        let mut probe = child(&root, name, "free");
        assert!(wait(&mut probe.0).unwrap().success());
        assert!(!root.join(name).exists());
    }
    assert_eq!(snapshot(&first), before);
    assert_eq!(snapshot(&second), before);
    let named = fs::symlink_metadata(&root).unwrap();
    assert!(named.is_dir());
    assert_eq!((named.dev(), named.ino()), (before.0, before.1));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}
