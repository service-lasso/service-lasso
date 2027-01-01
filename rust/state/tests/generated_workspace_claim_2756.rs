//! Generated-only per-workspace coordination, not product admission.
#![cfg(target_os = "linux")]
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
fn open_dir(path: &Path) -> io::Result<File> {
    let named = fs::symlink_metadata(path)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    let held = file.metadata()?;
    if !named.is_dir() || (named.dev(), named.ino()) != (held.dev(), held.ino()) {
        return Err(io::Error::other("directory unavailable"));
    }
    Ok(file)
}
fn key(parent: &File, name: &str) -> Vec<u8> {
    assert!(
        !name.is_empty()
            && name.len() <= 255
            && name != "."
            && name != ".."
            && !name.bytes().any(|b| b == b'/' || b == 0)
    );
    let m = parent.metadata().unwrap();
    assert!(m.is_dir() && m.ino() != 0);
    let mut data = b"generated-workspace-claim-v1\0".to_vec();
    data.extend(m.dev().to_be_bytes());
    data.extend(m.ino().to_be_bytes());
    data.extend((name.len() as u16).to_be_bytes());
    data.extend(name.as_bytes());
    data
}
fn object_name(record: &[u8]) -> String {
    format!("{:x}", Sha256::digest(record))
}
fn open_checked(anchor: &Path, record: &[u8]) -> io::Result<File> {
    open_index(anchor, &object_name(record), record)
}
fn open_index(anchor: &Path, index: &str, record: &[u8]) -> io::Result<File> {
    let path = anchor.join(index);
    let named = fs::symlink_metadata(&path)?;
    if !named.is_file()
        || named.nlink() != 1
        || named.uid() != unsafe { libc::geteuid() }
        || named.mode() & 0o777 != 0o600
    {
        return Err(io::Error::other("object unavailable"));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&path)?;
    let held = file.metadata()?;
    if (named.dev(), named.ino()) != (held.dev(), held.ino()) || held.len() > 512 {
        return Err(io::Error::other("object unavailable"));
    }
    let mut value = Vec::new();
    (&file).take(513).read_to_end(&mut value)?;
    if value != record {
        return Err(io::Error::other("record mismatch"));
    }
    let current = fs::symlink_metadata(&path)?;
    let after = file.metadata()?;
    if (current.dev(), current.ino()) != (held.dev(), held.ino())
        || (after.dev(), after.ino()) != (held.dev(), held.ino())
    {
        return Err(io::Error::other("object changed"));
    }
    Ok(file)
}
fn create(anchor: &Path, record: &[u8]) {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(anchor.join(object_name(record)))
        .unwrap();
    f.write_all(record).unwrap();
    f.sync_all().unwrap();
}
type Snapshot = (u64, u64, u32, u32, u64, u64, i64, i64, i64, i64, Vec<u8>);
fn snapshot(path: &Path) -> Snapshot {
    let m = fs::symlink_metadata(path).unwrap();
    (
        m.dev(),
        m.ino(),
        m.mode(),
        m.uid(),
        m.nlink(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
        fs::read(path).unwrap(),
    )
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
fn claim_child() {
    let parent = std::env::var_os("LASSO_2756_PARENT").unwrap();
    let anchor = std::env::var_os("LASSO_2756_ANCHOR").unwrap();
    let name = std::env::var("LASSO_2756_NAME").unwrap();
    assert!(name == "workspace-a" || name == "workspace-b");
    let parent = open_dir(Path::new(&parent)).unwrap();
    let file = open_checked(Path::new(&anchor), &key(&parent, &name)).unwrap();
    match std::env::var("LASSO_2756_MODE").unwrap().as_str() {
        "busy" => assert!(
            matches!(FileExt::try_lock_exclusive(&file),Err(e) if e.kind()==io::ErrorKind::WouldBlock)
        ),
        "hold" => {
            FileExt::try_lock_exclusive(&file).unwrap();
            println!("CLAIM_HELD");
            io::stdout().flush().unwrap();
            let mut byte = [0];
            io::stdin().read_exact(&mut byte).unwrap();
            FileExt::unlock(&file).unwrap();
        }
        _ => panic!("invalid generated mode"),
    }
}
fn spawn(parent: &Path, anchor: &Path, name: &str, mode: &str) -> Owned {
    Owned(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "claim_child", "--ignored", "--nocapture"])
            .env("LASSO_2756_PARENT", parent)
            .env("LASSO_2756_ANCHOR", anchor)
            .env("LASSO_2756_NAME", name)
            .env("LASSO_2756_MODE", mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}
fn holder(parent: &Path, anchor: &Path, name: &str) -> Owned {
    let mut child = spawn(parent, anchor, name, "hold");
    let output = child.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut sent = false;
        for line in BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if !sent && line.ends_with("CLAIM_HELD") {
                let _ = tx.send(());
                sent = true;
            }
        }
    });
    assert!(
        rx.recv_timeout(Duration::from_secs(5)).is_ok(),
        "generated child unavailable"
    );
    child
}
#[test]
fn generated_workspace_keys_are_independent_and_retained() {
    let temp = tempfile::tempdir().unwrap().keep();
    let parent = temp.join("parent");
    let anchor = temp.join("runtime");
    fs::create_dir(&parent).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o775)).unwrap();
    fs::create_dir(&anchor).unwrap();
    fs::set_permissions(&anchor, fs::Permissions::from_mode(0o700)).unwrap();
    let parent_held = open_dir(&parent).unwrap();
    let anchor_held = open_dir(&anchor).unwrap();
    let anchor_meta = anchor_held.metadata().unwrap();
    assert_eq!(anchor_meta.uid(), unsafe { libc::geteuid() });
    assert_eq!(anchor_meta.mode() & 0o777, 0o700);
    let a = key(&parent_held, "workspace-a");
    let b = key(&parent_held, "workspace-b");
    assert_ne!(a, b);
    assert_ne!(object_name(&a), object_name(&b));
    create(&anchor, &a);
    create(&anchor, &b);
    fs::write(anchor.join("unrelated"), b"keep").unwrap();
    let a_path = anchor.join(object_name(&a));
    let b_path = anchor.join(object_name(&b));
    let unrelated = anchor.join("unrelated");
    let before_a = snapshot(&a_path);
    let before_b = snapshot(&b_path);
    let before_other = snapshot(&unrelated);
    assert!(open_index(&anchor, &object_name(&a), &b).is_err());
    let first = open_checked(&anchor, &a).unwrap();
    FileExt::try_lock_exclusive(&first).unwrap();
    let mut busy = spawn(&parent, &anchor, "workspace-a", "busy");
    assert!(wait(&mut busy.0).unwrap().success());
    let mut second = holder(&parent, &anchor, "workspace-b");
    let second_probe = open_checked(&anchor, &b).unwrap();
    assert!(
        matches!(FileExt::try_lock_exclusive(&second_probe),Err(e) if e.kind()==io::ErrorKind::WouldBlock)
    );
    second.0.kill().unwrap();
    assert!(!wait(&mut second.0).unwrap().success());
    FileExt::try_lock_exclusive(&second_probe).unwrap();
    FileExt::unlock(&second_probe).unwrap();
    let first_probe = open_checked(&anchor, &a).unwrap();
    assert!(
        matches!(FileExt::try_lock_exclusive(&first_probe),Err(e) if e.kind()==io::ErrorKind::WouldBlock)
    );
    FileExt::unlock(&first).unwrap();
    FileExt::try_lock_exclusive(&first_probe).unwrap();
    FileExt::unlock(&first_probe).unwrap();
    assert_eq!(snapshot(&a_path), before_a);
    assert_eq!(snapshot(&b_path), before_b);
    assert_eq!(snapshot(&unrelated), before_other);
    for (path, held) in [(&parent, &parent_held), (&anchor, &anchor_held)] {
        let named = fs::symlink_metadata(path).unwrap();
        let meta = held.metadata().unwrap();
        assert!(named.is_dir() && (named.dev(), named.ino()) == (meta.dev(), meta.ino()));
    }
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&anchor).unwrap().count(), 3);
}
