#![cfg(target_os = "linux")]
//! Generated-only publication study. Run only in the reviewed private runner.
use lasso_catalog::{FreshOperatorCache, SelectedOperatorSlot, selected_operator_key};
use serde_json::json;
use std::{
    ffi::CString,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            fs::{MetadataExt, PermissionsExt},
            process::ExitStatusExt,
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

fn key() -> lasso_catalog::SelectedOperatorKey {
    let repo = "service-lasso/service-lasso-cli";
    let value = json!({"id":"@cli","role":"provider","version":"v1","artifact":{"kind":"archive","source":{"type":"github-release","repo":repo,"tag":"v1"},"platforms":{"default":{"assetName":"client.zip","assetUrl":format!("https://github.com/{repo}/releases/download/v1/client.zip"),"archiveType":"zip","command":"service-lassoctl","sha256":"0".repeat(64)}}}});
    selected_operator_key(&value, "@cli").unwrap()
}
fn at(parent: &File, name: &str, flags: i32, mode: u32) -> io::Result<File> {
    let name = CString::new(name).map_err(io::Error::other)?;
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            mode,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn dir_at(parent: &File, name: &str) -> io::Result<File> {
    let file = at(parent, name, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
    let m = file.metadata()?;
    if !m.is_dir() || m.ino() == 0 || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0
    {
        return Err(io::Error::other("unsafe-generated-directory"));
    }
    Ok(file)
}
fn id(file: &File) -> io::Result<(u64, u64)> {
    let m = file.metadata()?;
    if !m.is_dir() || m.ino() == 0 || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0
    {
        return Err(io::Error::other("identity"));
    }
    Ok((m.dev(), m.ino()))
}
fn mkdir(parent: &File, name: &str) -> io::Result<()> {
    let name = CString::new(name).map_err(io::Error::other)?;
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn stage(root: &File, name: &str, record: &[u8]) -> io::Result<(File, File, FreshOperatorCache)> {
    mkdir(root, name)?;
    let bundle = dir_at(root, name)?;
    let mut file = at(
        &bundle,
        "selection",
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        0o600,
    )?;
    file.write_all(record)?;
    file.sync_all()?;
    let created = file.metadata()?;
    if !created.is_file()
        || created.nlink() != 1
        || created.uid() != unsafe { libc::geteuid() }
        || created.mode() & 0o077 != 0
    {
        return Err(io::Error::other("record-identity"));
    }
    let mut held_record = at(&bundle, "selection", libc::O_RDONLY, 0)?;
    let opened = held_record.metadata()?;
    if (created.dev(), created.ino()) != (opened.dev(), opened.ino()) {
        return Err(io::Error::other("record-changed"));
    }
    let mut bytes = Vec::new();
    held_record.read_to_end(&mut bytes)?;
    if bytes != record {
        return Err(io::Error::other("record-changed"));
    }
    mkdir(&bundle, "cache")?;
    let cache_root = dir_at(&bundle, "cache")?;
    let cache =
        FreshOperatorCache::initialize(cache_root.try_clone()?).map_err(io::Error::other)?;
    cache.verify().map_err(io::Error::other)?;
    cache_root.sync_all()?;
    bundle.sync_all()?;
    root.sync_all()?;
    Ok((bundle, held_record, cache))
}
fn rename(root: &File, stage_name: &str, final_name: &str) -> io::Result<()> {
    let old = CString::new(stage_name).map_err(io::Error::other)?;
    let new = CString::new(final_name).map_err(io::Error::other)?;
    if unsafe {
        libc::renameat2(
            root.as_raw_fd(),
            old.as_ptr(),
            root.as_raw_fd(),
            new.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[derive(Clone, Copy)]
enum Fault {
    BeforeSync,
    AfterRenameSync,
    Unsupported,
    Identity,
}
fn injected_publish(
    root: &File,
    name: &str,
    held: &File,
    target: &str,
    fault: Fault,
) -> io::Result<()> {
    if id(&dir_at(root, name)?)? != id(held)? {
        return Err(io::Error::other("stage-changed"));
    }
    if matches!(fault, Fault::BeforeSync) {
        return Err(io::Error::other("injected-sync"));
    }
    if matches!(fault, Fault::Unsupported) {
        return Err(io::Error::from_raw_os_error(libc::ENOSYS));
    }
    rename(root, name, target)?;
    if matches!(fault, Fault::AfterRenameSync) {
        return Err(io::Error::other("injected-sync"));
    }
    root.sync_all()
}

#[test]
#[ignore = "reviewed generated-only child; run only through the D27 runner"]
fn generated_d27_child() -> io::Result<()> {
    let fd: i32 = std::env::var("D27_FD")
        .map_err(io::Error::other)?
        .parse()
        .map_err(io::Error::other)?;
    let expected_dev: u64 = std::env::var("D27_DEV")
        .map_err(io::Error::other)?
        .parse()
        .map_err(io::Error::other)?;
    let expected_ino: u64 = std::env::var("D27_INO")
        .map_err(io::Error::other)?
        .parse()
        .map_err(io::Error::other)?;
    let label = std::env::var("D27_LABEL").map_err(io::Error::other)?;
    if !matches!(label.as_str(), "a" | "b") {
        return Err(io::Error::other("label"));
    }
    if fd < 3 || unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
        return Err(io::Error::other("capability"));
    }
    let root = unsafe { File::from_raw_fd(fd) };
    if id(&root)? != (expected_dev, expected_ino) {
        return Err(io::Error::other("namespace"));
    }
    let selection = key();
    let name = format!("stage-{label}");
    let (bundle, _record, _cache) = stage(&root, &name, selection.record())?;
    let held = id(&bundle)?;
    println!("\nD27_READY");
    let mut command = [0];
    io::stdin().read_exact(&mut command)?;
    if command != *b"p" || id(&dir_at(&root, &name)?)? != held {
        return Err(io::Error::other("stage-changed"));
    }
    match rename(&root, &name, selection.lookup()) {
        Ok(()) => println!("\nD27_PUBLISHED"),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            println!("\nD27_COLLISION");
            return Ok(());
        }
        Err(e) => return Err(e),
    }
    root.sync_all()?;
    io::stdin().read_exact(&mut command)?;
    Err(io::Error::other("unexpected-release"))
}

struct Owned(Child);
impl Owned {
    fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::other("child-exit-unverified"));
            }
            if let Some(status) = self.0.try_wait()? {
                if Instant::now() >= deadline {
                    return Err(io::Error::other("child-exit-unverified"));
                }
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn kill_exact(&mut self) -> io::Result<()> {
        if self.0.try_wait()?.is_some() {
            return Err(io::Error::other("child-not-live"));
        }
        self.0.kill()?;
        if self.wait()?.signal() != Some(libc::SIGKILL) {
            return Err(io::Error::other("unexpected-child-exit"));
        }
        Ok(())
    }
    fn stop(&mut self) -> io::Result<()> {
        if self.0.try_wait()?.is_none() {
            self.0.kill()?;
        }
        self.wait().map(|_| ())
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        if self.stop().is_err() {
            eprintln!("D27_CHILD_CLEANUP_UNVERIFIED");
        }
    }
}
fn child(root: &File, label: &str) -> io::Result<(Owned, Receiver<String>)> {
    // The reviewed single-test runner closes inherited descriptors and does
    // not spawn concurrently. Refuse unexpected inheritable descriptors.
    for entry in fs::read_dir("/proc/self/fd")? {
        let name = entry?.file_name();
        if let Ok(fd) = name.to_string_lossy().parse::<i32>()
            && fd > 2
        {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
                return Err(io::Error::other("inheritable-descriptor"));
            }
        }
    }
    let meta = root.metadata()?;
    let dup = unsafe { libc::fcntl(root.as_raw_fd(), libc::F_DUPFD, 3) };
    if dup < 0 {
        return Err(io::Error::last_os_error());
    }
    let cap = unsafe { File::from_raw_fd(dup) };
    let process = Command::new(std::env::current_exe()?)
        .args(["--exact", "generated_d27_child", "--ignored", "--nocapture"])
        .env_clear()
        .env("D27_FD", dup.to_string())
        .env("D27_DEV", meta.dev().to_string())
        .env("D27_INO", meta.ino().to_string())
        .env("D27_LABEL", label)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    drop(cap);
    let mut owned = Owned(process);
    let stdout = owned
        .0
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("pipe"))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout.take(4096)).lines() {
            match line {
                Ok(value)
                    if matches!(
                        value.as_str(),
                        "D27_READY" | "D27_PUBLISHED" | "D27_COLLISION"
                    ) =>
                {
                    let _ = tx.send(value);
                }
                Ok(value)
                    if value.is_empty()
                        || value == "running 1 test"
                        || value == "test generated_d27_child ... " =>
                {
                    ()
                }
                _ => {
                    let _ = tx.send("invalid".into());
                }
            }
        }
    });
    Ok((owned, rx))
}
fn expect(rx: &Receiver<String>, value: &str) -> io::Result<()> {
    if rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(io::Error::other)?
        != value
    {
        return Err(io::Error::other("event"));
    }
    Ok(())
}
fn publish(child: &mut Owned) -> io::Result<()> {
    child
        .0
        .stdin
        .as_mut()
        .ok_or_else(|| io::Error::other("pipe"))?
        .write_all(b"p")
}
fn fixture() -> io::Result<(PathBuf, File)> {
    let path = tempfile::tempdir()?.keep();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    let root = File::open(&path)?;
    Ok((path, root))
}
fn bundle_bytes(path: &Path) -> io::Result<(Vec<u8>, Vec<u8>)> {
    Ok((
        fs::read(path.join("selection"))?,
        fs::read(path.join("cache/cache.lock"))?,
    ))
}

#[test]
#[ignore = "generated-only publication; run only through the reviewed D27 runner"]
fn generated_d27_race_and_interruption() -> io::Result<()> {
    let (before_path, before_root) = fixture()?;
    let (mut before, before_rx) = child(&before_root, "a")?;
    expect(&before_rx, "D27_READY")?;
    let held = dir_at(&before_root, "stage-a")?;
    let held_id = id(&held)?;
    before.kill_exact()?;
    if id(&dir_at(&before_root, "stage-a")?)? != held_id
        || before_path.join(key().lookup()).try_exists()?
    {
        return Err(io::Error::other("prepublication"));
    }

    let (path, root) = fixture()?;
    let (mut a, arx) = child(&root, "a")?;
    let (mut b, brx) = child(&root, "b")?;
    expect(&arx, "D27_READY")?;
    expect(&brx, "D27_READY")?;
    let a_held = dir_at(&root, "stage-a")?;
    let a_id = id(&a_held)?;
    let b_held = dir_at(&root, "stage-b")?;
    let b_id = id(&b_held)?;
    let a_bytes = bundle_bytes(&path.join("stage-a"))?;
    let b_bytes = bundle_bytes(&path.join("stage-b"))?;
    publish(&mut a)?;
    publish(&mut b)?;
    let a_result = arx
        .recv_timeout(Duration::from_secs(10))
        .map_err(io::Error::other)?;
    let b_result = brx
        .recv_timeout(Duration::from_secs(10))
        .map_err(io::Error::other)?;
    let (winner, loser, loser_name, winner_bytes) = match (a_result.as_str(), b_result.as_str()) {
        ("D27_PUBLISHED", "D27_COLLISION") => (a_id, b_id, "stage-b", a_bytes),
        ("D27_COLLISION", "D27_PUBLISHED") => (b_id, a_id, "stage-a", b_bytes),
        _ => return Err(io::Error::other("contender-outcome")),
    };
    let final_path = path.join(key().lookup());
    if id(&dir_at(&root, key().lookup())?)? != winner || id(&dir_at(&root, loser_name)?)? != loser {
        return Err(io::Error::other("published-identity"));
    }
    if winner_bytes.0 != key().record() || bundle_bytes(&final_path)? != winner_bytes {
        return Err(io::Error::other("selection"));
    }
    if loser_name == "stage-b" {
        if !b.wait()?.success() {
            return Err(io::Error::other("loser-exit"));
        }
        a.kill_exact()?;
    } else {
        if !a.wait()?.success() {
            return Err(io::Error::other("loser-exit"));
        }
        b.kill_exact()?;
    }
    root.sync_all()?;
    let slot = SelectedOperatorSlot::open(root.try_clone()?, &key())
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::other("missing-slot"))?;
    slot.verify().map_err(io::Error::other)?;
    if id(&dir_at(&root, key().lookup())?)? != winner || bundle_bytes(&final_path)? != winner_bytes
    {
        return Err(io::Error::other("reopen-identity"));
    }
    println!("\nD27_GENERATED_OBSERVED");
    Ok(())
}

#[test]
#[ignore = "generated-only failure controls; run only through the reviewed D27 runner"]
fn generated_d27_injected_failures() -> io::Result<()> {
    for fault in [
        Fault::BeforeSync,
        Fault::AfterRenameSync,
        Fault::Unsupported,
        Fault::Identity,
    ] {
        let (path, root) = fixture()?;
        let selection = key();
        let (held, _record, cache) = stage(&root, "stage-a", selection.record())?;
        let held_id = id(&held)?;
        let replacement = if matches!(fault, Fault::Identity) {
            fs::rename(path.join("stage-a"), path.join("retained"))?;
            mkdir(&root, "stage-a")?;
            let replacement = dir_at(&root, "stage-a")?;
            if id(&replacement)? == held_id {
                return Err(io::Error::other("replacement-identity"));
            }
            Some((replacement, id(&dir_at(&root, "stage-a")?)?))
        } else {
            None
        };
        let result = injected_publish(&root, "stage-a", &held, selection.lookup(), fault);
        let error = result
            .err()
            .ok_or_else(|| io::Error::other("injection-not-refused"))?;
        if matches!(fault, Fault::Unsupported) && error.raw_os_error() != Some(libc::ENOSYS) {
            return Err(io::Error::other("unsupported-category"));
        }
        if matches!(fault, Fault::BeforeSync | Fault::AfterRenameSync)
            && error.to_string() != "injected-sync"
        {
            return Err(io::Error::other("sync-category"));
        }
        if matches!(fault, Fault::Identity) && error.to_string() != "stage-changed" {
            return Err(io::Error::other("identity-category"));
        }
        if let Some((replacement, replacement_id)) = replacement {
            if id(&replacement)? != replacement_id
                || id(&dir_at(&root, "stage-a")?)? != replacement_id
            {
                return Err(io::Error::other("replacement-changed"));
            }
        }
        let retained = if matches!(fault, Fault::AfterRenameSync) {
            selection.lookup()
        } else if matches!(fault, Fault::Identity) {
            "retained"
        } else {
            "stage-a"
        };
        if id(&dir_at(&root, retained)?)? != held_id
            || fs::read(path.join(retained).join("selection"))? != selection.record()
        {
            return Err(io::Error::other("failure-changed"));
        }
        if !matches!(fault, Fault::AfterRenameSync) && path.join(selection.lookup()).try_exists()? {
            return Err(io::Error::other("unexpected-final"));
        }
        cache.release().map_err(io::Error::other)?;
        if matches!(fault, Fault::AfterRenameSync) {
            root.sync_all()?;
            let slot = SelectedOperatorSlot::open(root.try_clone()?, &selection)
                .map_err(io::Error::other)?
                .ok_or_else(|| io::Error::other("missing-slot"))?;
            slot.verify().map_err(io::Error::other)?;
        }
    }
    println!("\nD27_FAILURES_OBSERVED");
    Ok(())
}
