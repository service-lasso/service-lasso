//! Generated-only feasibility control; no product admission or existing data.
use fs2::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

fn directory(path: &Path) -> io::Result<File> {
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
        return Err(io::Error::other("type"));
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
    if row.dwFileAttributes & 0x400 != 0 || row.dwFileAttributes & 0x10 == 0 {
        return Err(io::Error::other("type"));
    }
    Ok((
        row.dwVolumeSerialNumber.into(),
        row.nFileIndexHigh.into(),
        row.nFileIndexLow.into(),
    ))
}
fn denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
        || error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}
struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
#[cfg(unix)]
fn duplicate(held: &File) -> io::Result<(File, String)> {
    use std::os::unix::io::{AsRawFd, FromRawFd};
    let fd = unsafe { libc::fcntl(held.as_raw_fd(), libc::F_DUPFD, 3) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((unsafe { File::from_raw_fd(fd) }, fd.to_string()))
}
#[cfg(windows)]
fn duplicate(held: &File) -> io::Result<(File, String)> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::{
        Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle},
        System::Threading::GetCurrentProcess,
    };
    let mut handle = std::ptr::null_mut();
    let process = unsafe { GetCurrentProcess() };
    if unsafe {
        DuplicateHandle(
            process,
            held.as_raw_handle(),
            process,
            &mut handle,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok((
        unsafe { File::from_raw_handle(handle) },
        (handle as usize).to_string(),
    ))
}
#[cfg(unix)]
fn inherited(value: &str) -> io::Result<File> {
    use std::os::unix::io::{AsRawFd, FromRawFd};
    let fd: i32 = value.parse().map_err(|_| io::Error::other("capability"))?;
    if fd < 3 {
        return Err(io::Error::other("capability"));
    }
    let cap = unsafe { File::from_raw_fd(fd) };
    let expected = identity(&cap)?;
    let reopened = unsafe {
        libc::openat(
            cap.as_raw_fd(),
            c".".as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if reopened < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(reopened) };
    if identity(&file)? != expected {
        return Err(io::Error::other("identity"));
    }
    Ok(file)
}
#[cfg(windows)]
fn inherited(value: &str) -> io::Result<File> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::{
        Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE, ReOpenFile,
        },
    };
    let raw: usize = value.parse().map_err(|_| io::Error::other("capability"))?;
    if raw == 0 {
        return Err(io::Error::other("capability"));
    }
    let cap = unsafe { File::from_raw_handle(raw as *mut _) };
    let expected = identity(&cap)?;
    let handle = unsafe {
        ReOpenFile(
            cap.as_raw_handle(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_handle(handle) };
    if identity(&file)? != expected {
        return Err(io::Error::other("identity"));
    }
    Ok(file)
}
fn spawn(held: &File, role: &str) -> io::Result<Owned> {
    let (cap, value) = duplicate(held)?;
    let child = Command::new(std::env::current_exe()?)
        .args(["--exact", "child_claim", "--ignored", "--nocapture"])
        .env_remove("LASSO_2804_ROOT")
        .env("LASSO_2804_CAP", value)
        .env("LASSO_2804_ROLE", role)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    drop(cap);
    Ok(Owned(child))
}
fn signal(child: &mut Owned, expected: &'static str) -> io::Result<()> {
    let stdout = child
        .0
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("pipe"))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut sent = false;
        for line in BufReader::new(stdout).lines() {
            if !sent && line.is_ok_and(|value| value.contains(expected)) {
                let _ = tx.send(true);
                sent = true;
            }
        }
        if !sent {
            let _ = tx.send(false);
        }
    });
    if rx.recv_timeout(Duration::from_secs(10)).unwrap_or(false) {
        Ok(())
    } else {
        Err(io::Error::other("child-observation"))
    }
}
#[test]
#[ignore]
fn child_claim() -> io::Result<()> {
    let cap = std::env::var("LASSO_2804_CAP").map_err(|_| io::Error::other("capability"))?;
    let role = std::env::var("LASSO_2804_ROLE").map_err(|_| io::Error::other("role"))?;
    let file = inherited(&cap)?;
    if role == "contender" {
        match FileExt::try_lock_exclusive(&file) {
            Err(e) if denied(&e) => println!("CLAIM_DENIED"),
            _ => return Err(io::Error::other("contention")),
        }
    } else if role == "holder" {
        FileExt::try_lock_exclusive(&file)?;
        println!("CLAIM_HELD");
        let mut byte = [0u8; 1];
        let _ = io::stdin().read(&mut byte)?;
    } else {
        return Err(io::Error::other("role"));
    }
    Ok(())
}
#[test]
fn generated_directory_claim() -> io::Result<()> {
    eprintln!("\nCLAIM_2804_STAGE=root");
    let root = tempfile::tempdir()?.keep();
    eprintln!("\nCLAIM_2804_STAGE=open");
    let held = directory(&root)?;
    eprintln!("\nCLAIM_2804_STAGE=identity");
    let id = identity(&held)?;
    if identity(&directory(&root)?)? != id {
        return Err(io::Error::other("identity"));
    }
    eprintln!("\nCLAIM_2804_STAGE=parent-lock");
    FileExt::try_lock_exclusive(&held)?;
    eprintln!("\nCLAIM_2804_STAGE=direct-refusal");
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", "child_claim", "--ignored", "--nocapture"])
        .env_remove("LASSO_2804_CAP")
        .env("LASSO_2804_ROOT", &root)
        .env("LASSO_2804_ROLE", "holder")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success()
        || identity(&directory(&root)?)? != id
        || fs::read_dir(&root)?.next().is_some()
    {
        return Err(io::Error::other("direct-invocation"));
    }
    eprintln!("\nCLAIM_2804_STAGE=contender-spawn");
    let mut contender = spawn(&held, "contender")?;
    eprintln!("\nCLAIM_2804_STAGE=contender-denial");
    signal(&mut contender, "CLAIM_DENIED")?;
    if !contender.0.wait()?.success() {
        return Err(io::Error::other("contender"));
    }
    eprintln!("\nCLAIM_2804_STAGE=parent-unlock");
    FileExt::unlock(&held)?;
    eprintln!("\nCLAIM_2804_STAGE=forced-holder-spawn");
    let mut holder = spawn(&held, "holder")?;
    eprintln!("\nCLAIM_2804_STAGE=forced-holder-ready");
    signal(&mut holder, "CLAIM_HELD")?;
    eprintln!("\nCLAIM_2804_STAGE=forced-contention");
    match FileExt::try_lock_exclusive(&held) {
        Err(e) if denied(&e) => (),
        _ => return Err(io::Error::other("contention")),
    }
    eprintln!("\nCLAIM_2804_STAGE=forced-exit");
    holder.0.kill()?;
    eprintln!("\nCLAIM_2804_STAGE=forced-reacquire");
    holder.0.wait()?;
    FileExt::try_lock_exclusive(&held)?;
    FileExt::unlock(&held)?;
    eprintln!("\nCLAIM_2804_STAGE=normal-holder-spawn");
    let mut normal = spawn(&held, "holder")?;
    eprintln!("\nCLAIM_2804_STAGE=normal-holder-ready");
    signal(&mut normal, "CLAIM_HELD")?;
    eprintln!("\nCLAIM_2804_STAGE=normal-release");
    drop(normal.0.stdin.take());
    if !normal.0.wait()?.success() {
        return Err(io::Error::other("normal-close"));
    }
    FileExt::try_lock_exclusive(&held)?;
    FileExt::unlock(&held)?;
    eprintln!("\nCLAIM_2804_STAGE=final-identity");
    if identity(&directory(&root)?)? != id || fs::read_dir(&root)?.next().is_some() {
        return Err(io::Error::other("final-identity"));
    }
    eprintln!("\nCLAIM_2804_STAGE=cleanup");
    drop(held);
    fs::remove_dir(&root)?;
    eprintln!("\nCLAIM_2804_STAGE=complete");
    println!("CLAIM_2804=observed");
    Ok(())
}
