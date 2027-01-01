//! Generated-only Windows mutex mechanics; no product or cross-session authority.
#![cfg(windows)]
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
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{
            FILE_READ_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE, ReOpenFile,
        },
    };
    let raw: usize = value.parse().map_err(|_| io::Error::other("capability"))?;
    if raw == 0 {
        return Err(io::Error::other("capability"));
    }
    let cap = unsafe { File::from_raw_handle(raw as *mut _) };
    if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") { println!("\nMUTEX_CHILD=child-directory-identity"); }
    let expected = identity(&cap)?;
    if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") { println!("\nMUTEX_CHILD=child-directory-reopen"); }
    let handle = unsafe {
        ReOpenFile(
            cap.as_raw_handle(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let error = io::Error::last_os_error();
        if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") {
            let category = match error.raw_os_error() {
                Some(5) => "error-5", Some(6) => "error-6", Some(32) => "error-32",
                Some(87) => "error-87", _ => "other",
            };
            println!("\nMUTEX_REOPEN={category}");
        }
        return Err(error);
    }
    if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") { println!("\nMUTEX_REOPEN=success"); }
    let file = unsafe { File::from_raw_handle(handle) };
    if std::env::var("LASSO_2804_ROLE").as_deref() == Ok("independent") { println!("\nMUTEX_CHILD=child-directory-recheck"); }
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
            if expected == "MUTEX_INDEPENDENT" && let Ok(value) = &line {
                for category in ["success", "error-5", "error-6", "error-32", "error-87", "other"] {
                    if value == &format!("MUTEX_REOPEN={category}") { println!("\nMUTEX_REOPEN={category}"); }
                }
                    for label in ["child-start", "child-capability", "child-directory", "child-directory-identity", "child-directory-reopen", "child-directory-recheck", "child-mutex", "child-acquire", "child-release", "child-signal"] {
                        if value == &format!("MUTEX_CHILD={label}") {
                            println!("\nMUTEX_CHILD={label}");
                        }
                    }
            }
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
    let root = tempfile::tempdir()?.keep();
    let held = directory(&root)?;
    let id = identity(&held)?;
    if identity(&directory(&root)?)? != id {
        return Err(io::Error::other("identity"));
    }
    FileExt::try_lock_exclusive(&held)?;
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
    let mut contender = spawn(&held, "contender")?;
    signal(&mut contender, "CLAIM_DENIED")?;
    if !contender.0.wait()?.success() {
        return Err(io::Error::other("contender"));
    }
    FileExt::unlock(&held)?;
    let mut holder = spawn(&held, "holder")?;
    signal(&mut holder, "CLAIM_HELD")?;
    match FileExt::try_lock_exclusive(&held) {
        Err(e) if denied(&e) => (),
        _ => return Err(io::Error::other("contention")),
    }
    holder.0.kill()?;
    holder.0.wait()?;
    FileExt::try_lock_exclusive(&held)?;
    FileExt::unlock(&held)?;
    let mut normal = spawn(&held, "holder")?;
    signal(&mut normal, "CLAIM_HELD")?;
    drop(normal.0.stdin.take());
    if !normal.0.wait()?.success() {
        return Err(io::Error::other("normal-close"));
    }
    FileExt::try_lock_exclusive(&held)?;
    FileExt::unlock(&held)?;
    if identity(&directory(&root)?)? != id || fs::read_dir(&root)?.next().is_some() {
        return Err(io::Error::other("final-identity"));
    }
    drop(held);
    fs::remove_dir(&root)?;
    println!("CLAIM_2804=observed");
    Ok(())
}

// The following helpers exist only in this generated mechanics control.
mod mutex_control {
    use super::*;
    use std::{ffi::c_void, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER,
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                GetSecurityInfo, SE_KERNEL_OBJECT,
            },
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorControl,
            GetTokenInformation, IsValidSid, OWNER_SECURITY_INFORMATION, SE_DACL_PROTECTED,
            SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        System::Threading::{
            CreateMutexExW, GetCurrentProcess, OpenProcessToken, ReleaseMutex, WaitForSingleObject,
        },
    };
    const ACCESS: u32 = 0x0012_0001;
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    struct Local(*mut c_void);
    impl Drop for Local {
        fn drop(&mut self) {
            unsafe {
                LocalFree(self.0);
            }
        }
    }
    fn err() -> io::Error {
        io::Error::last_os_error()
    }
    fn fail(name: &'static str) -> io::Error {
        io::Error::other(name)
    }
    fn user() -> io::Result<Vec<usize>> {
        unsafe {
            let mut raw = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) == 0 {
                return Err(err());
            }
            let token = Handle(raw);
            let mut size = 0;
            GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut size);
            if size == 0 || size > 65536 {
                return Err(fail("token"));
            }
            let mut buf = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
            if GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), size, &mut size)
                == 0
            {
                return Err(err());
            }
            Ok(buf)
        }
    }
    fn mutex(root: &File) -> io::Result<Handle> {
        unsafe {
            let (volume, high, low) = identity(root)?;
            let name: Vec<u16> =
                format!("Local\\ServiceLasso2804Test-{volume:08x}-{high:08x}-{low:08x}\0")
                    .encode_utf16()
                    .collect();
            let storage = user()?;
            let sid = (*(storage.as_ptr().cast::<TOKEN_USER>())).User.Sid;
            let mut text = ptr::null_mut();
            if ConvertSidToStringSidW(sid, &mut text) == 0 {
                return Err(err());
            }
            let _text = Local(text.cast());
            let mut len = 0;
            while *text.add(len) != 0 {
                len += 1
            }
            let id = String::from_utf16(std::slice::from_raw_parts(text, len))
                .map_err(|_| fail("sid"))?;
            let sddl: Vec<u16> = format!("O:{id}D:P(A;;0x{ACCESS:08x};;;{id})\0")
                .encode_utf16()
                .collect();
            let mut descriptor = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                ptr::null_mut(),
            ) == 0
            {
                return Err(err());
            }
            let _descriptor = Local(descriptor.cast());
            let attrs = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let raw = CreateMutexExW(&attrs, name.as_ptr(), 0, ACCESS);
            if raw.is_null() {
                return Err(err());
            }
            let result = Handle(raw);
            let mut owner = ptr::null_mut();
            let mut acl = ptr::null_mut();
            let mut actual = ptr::null_mut();
            let status = GetSecurityInfo(
                result.0,
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut acl,
                ptr::null_mut(),
                &mut actual,
            );
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            let _actual = Local(actual.cast());
            if owner.is_null() || acl.is_null() || EqualSid(owner, sid) == 0 || (*acl).AceCount != 1
            {
                return Err(fail("object-security"));
            }
            let mut control = 0;
            let mut revision = 0;
            if GetSecurityDescriptorControl(actual, &mut control, &mut revision) == 0
                || control & SE_DACL_PROTECTED == 0
            {
                return Err(fail("object-security"));
            }
            let mut raw = ptr::null_mut();
            if GetAce(acl, 0, &mut raw) == 0 || raw.is_null() {
                return Err(err());
            }
            let offset = (raw as usize)
                .checked_sub(acl as usize)
                .ok_or_else(|| fail("object-security"))?;
            if offset
                .checked_add(std::mem::size_of::<ACE_HEADER>())
                .is_none_or(|end| end > (*acl).AclSize as usize)
            {
                return Err(fail("object-security"));
            }
            let header = &*raw.cast::<ACE_HEADER>();
            let sid_offset = std::mem::offset_of!(ACCESS_ALLOWED_ACE, SidStart);
            if header.AceType != 0
                || header.AceFlags != 0
                || (header.AceSize as usize) < sid_offset + 8
                || offset
                    .checked_add(header.AceSize as usize)
                    .is_none_or(|end| end > (*acl).AclSize as usize)
            {
                return Err(fail("object-security"));
            }
            let ace = &*raw.cast::<ACCESS_ALLOWED_ACE>();
            let sid_ptr = ptr::addr_of!(ace.SidStart).cast::<u8>();
            let count = *sid_ptr.add(1) as usize;
            if count > 15
                || sid_offset + 8 + count * 4 > header.AceSize as usize
                || IsValidSid(sid_ptr.cast_mut().cast()) == 0
            {
                return Err(fail("object-security"));
            }
            if ace.Mask != ACCESS || EqualSid(sid_ptr.cast_mut().cast(), sid) == 0 {
                return Err(fail("object-security"));
            }
            Ok(result)
        }
    }
    fn release(h: &Handle) -> io::Result<()> {
        if unsafe { ReleaseMutex(h.0) } == 0 {
            Err(err())
        } else {
            Ok(())
        }
    }
    fn wait(h: &Handle) -> u32 {
        unsafe { WaitForSingleObject(h.0, 0) }
    }
    // A bounded, generated-fixture comparison only; this is not product admission.
    type SnapshotRow = (String, u8, (u64, u64, u64), Vec<u8>);
    fn snapshot(root: &Path) -> io::Result<Vec<SnapshotRow>> {
        fn visit(
            root: &Path,
            dir: &Path,
            out: &mut Vec<SnapshotRow>,
            total: &mut usize,
        ) -> io::Result<()> {
            use std::os::windows::{
                fs::{MetadataExt, OpenOptionsExt},
                io::AsRawHandle,
            };
            use windows_sys::Win32::Storage::FileSystem::{
                BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
                GetFileInformationByHandle,
            };
            for item in fs::read_dir(dir)? {
                let path = item?.path();
                let meta = fs::symlink_metadata(&path)?;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(fail("reparse"));
                }
                let is_dir = meta.is_dir();
                if !is_dir && !meta.is_file() {
                    return Err(fail("fixture"));
                }
                let flags = FILE_FLAG_OPEN_REPARSE_POINT
                    | if is_dir {
                        FILE_FLAG_BACKUP_SEMANTICS
                    } else {
                        0
                    };
                let mut file = OpenOptions::new()
                    .read(true)
                    .custom_flags(flags)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .open(&path)?;
                let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
                if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) }
                    == 0
                {
                    return Err(err());
                }
                let info = unsafe { info.assume_init() };
                if info.dwFileAttributes & 0x400 != 0
                    || ((info.dwFileAttributes & 0x10) != 0) != is_dir
                    || (!is_dir && info.nNumberOfLinks != 1)
                {
                    return Err(fail("fixture"));
                }
                let id = (
                    u64::from(info.dwVolumeSerialNumber),
                    u64::from(info.nFileIndexHigh),
                    u64::from(info.nFileIndexLow),
                );
                let rel = path
                    .strip_prefix(root)
                    .map_err(|_| fail("path"))?
                    .to_str()
                    .ok_or_else(|| fail("path"))?
                    .to_owned();
                let mut bytes = Vec::new();
                if !is_dir {
                    if meta.len() > 1024 * 1024 {
                        return Err(fail("fixture"));
                    }
                    file.by_ref()
                        .take(1024 * 1024 + 1)
                        .read_to_end(&mut bytes)?;
                    if bytes.len() as u64 != meta.len() {
                        return Err(fail("fixture"));
                    }
                }
                *total = total
                    .checked_add(bytes.len())
                    .ok_or_else(|| fail("fixture"))?;
                if *total > 4 * 1024 * 1024 {
                    return Err(fail("fixture"));
                }
                out.push((rel, if is_dir { 1 } else { 2 }, id, bytes));
                if out.len() > 128 {
                    return Err(fail("fixture"));
                }
                if is_dir {
                    visit(root, &path, out, total)?;
                }
            }
            Ok(())
        }
        let mut out = Vec::new();
        let mut total = 0;
        visit(root, root, &mut out, &mut total)?;
        out.sort();
        Ok(out)
    }
    fn generated_unambiguous(root: &Path) -> io::Result<bool> {
        let names = fs::read_dir(root)?
            .map(|x| x.map(|e| e.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        Ok(names.len() == 1 && names[0] == ".service-lasso")
    }
    fn mutex_spawn(root: &File, role: &str) -> io::Result<Owned> {
        if role == "independent" { println!("\nMUTEX_CHILD=parent-duplicate"); }
        let (cap, value) = duplicate(root)?;
        if role == "independent" { println!("\nMUTEX_CHILD=parent-spawn"); }
        let child = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "mutex_control::mutex_child",
                "--ignored",
                "--nocapture",
            ])
            .env("LASSO_2804_CAP", value)
            .env("LASSO_2804_ROLE", role)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        if role == "independent" { println!("\nMUTEX_CHILD=parent-spawned"); }
        drop(cap);
        Ok(Owned(child))
    }
    #[test]
    #[ignore]
    fn mutex_child() -> io::Result<()> {
        println!("\nMUTEX_CHILD=child-start");
        let cap = std::env::var("LASSO_2804_CAP").map_err(|_| fail("capability"))?;
        println!("\nMUTEX_CHILD=child-capability");
        let role = std::env::var("LASSO_2804_ROLE").map_err(|_| fail("role"))?;
        println!("\nMUTEX_CHILD=child-directory");
        let root = inherited(&cap)?;
        println!("\nMUTEX_CHILD=child-mutex");
        let h = mutex(&root)?;
        match role.as_str() {
            "contender" => {
                if wait(&h) != WAIT_TIMEOUT {
                    return Err(fail("contention"));
                }
                println!("MUTEX_DENIED");
            }
            "independent" => {
                println!("\nMUTEX_CHILD=child-acquire");
                if wait(&h) != WAIT_OBJECT_0 {
                    return Err(fail("independence"));
                }
                println!("\nMUTEX_CHILD=child-release");
                release(&h)?;
                println!("\nMUTEX_CHILD=child-signal");
                println!("MUTEX_INDEPENDENT");
            }
            "holder" => {
                if wait(&h) != WAIT_OBJECT_0 {
                    return Err(fail("acquire"));
                }
                println!("MUTEX_HELD");
                let mut b = [0];
                let _ = io::stdin().read(&mut b)?;
                release(&h)?;
            }
            _ => return Err(fail("role")),
        }
        Ok(())
    }
    fn snapshot_controls(parent: &Path) -> io::Result<()> {
        let kind = parent.join("snapshot-kind");
        fs::create_dir(&kind)?;
        let entry = kind.join("entry");
        fs::create_dir(&entry)?;
        let before = snapshot(&kind)?;
        fs::remove_dir(&entry)?;
        fs::write(&entry, [])?;
        let after = snapshot(&kind)?;
        if before == after {
            return Err(fail("snapshot-type"));
        }
        let links = parent.join("snapshot-links");
        fs::create_dir(&links)?;
        let one = links.join("one");
        let two = links.join("two");
        fs::write(&one, b"generated")?;
        fs::hard_link(&one, &two)?;
        if snapshot(&links).is_ok() {
            return Err(fail("snapshot-links"));
        }
        Ok(())
    }
    #[test]
    fn generated_mutex_mechanics() -> io::Result<()> {
        println!("\nMUTEX_STAGE=fixture");
        let parent = tempfile::tempdir()?.keep();
        println!("\nMUTEX_STAGE=snapshot-controls");
        snapshot_controls(&parent)?;
        let first = parent.join("first");
        let second = parent.join("second");
        let ambiguous = parent.join("ambiguous");
        println!("\nMUTEX_STAGE=workspace");
        drop(lasso_state::create_private_workspace(&first).map_err(|_| fail("workspace"))?);
        drop(lasso_state::create_private_workspace(&second).map_err(|_| fail("workspace"))?);
        drop(lasso_state::create_private_workspace(&ambiguous).map_err(|_| fail("workspace"))?);
        fs::write(ambiguous.join("unknown-generated"), b"generated")?;
        println!("\nMUTEX_STAGE=root-identity");
        let root = directory(&first)?;
        let other = directory(&second)?;
        let unsure = directory(&ambiguous)?;
        let expected = identity(&root)?;
        if identity(&other)? == expected || identity(&unsure)? == expected {
            return Err(fail("identity"));
        }
        println!("\nMUTEX_STAGE=snapshot-before");
        let before = snapshot(&first)?;
        println!("\nMUTEX_STAGE=mutex-create");
        let h = mutex(&root)?;
        if wait(&h) != WAIT_OBJECT_0 {
            return Err(fail("acquire"));
        }
        println!("\nMUTEX_STAGE=independent-child");
        let mut independent = mutex_spawn(&other, "independent")?;
        println!("\nMUTEX_CHILD=parent-signal");
        signal(&mut independent, "MUTEX_INDEPENDENT")?;
        println!("\nMUTEX_CHILD=parent-exit");
        if !independent.0.wait()?.success() {
            return Err(fail("independence"));
        }
        println!("\nMUTEX_STAGE=contender-child");
        let mut contender = mutex_spawn(&root, "contender")?;
        signal(&mut contender, "MUTEX_DENIED")?;
        if !contender.0.wait()?.success() {
            return Err(fail("contender"));
        }
        println!("\nMUTEX_STAGE=recursive");
        if wait(&h) != WAIT_OBJECT_0 {
            return Err(fail("recursive"));
        }
        release(&h)?;
        let mut contender = mutex_spawn(&root, "contender")?;
        signal(&mut contender, "MUTEX_DENIED")?;
        if !contender.0.wait()?.success() {
            return Err(fail("contender"));
        }
        println!("\nMUTEX_STAGE=wrong-thread");
        let raw = h.0 as usize;
        if thread::spawn(move || unsafe { ReleaseMutex(raw as HANDLE) })
            .join()
            .map_err(|_| fail("thread"))?
            != 0
        {
            return Err(fail("wrong-thread"));
        }
        release(&h)?;
        println!("\nMUTEX_STAGE=normal-exit");
        let mut normal = mutex_spawn(&root, "holder")?;
        signal(&mut normal, "MUTEX_HELD")?;
        if wait(&h) != WAIT_TIMEOUT {
            return Err(fail("contention"));
        }
        drop(normal.0.stdin.take());
        if !normal.0.wait()?.success() || wait(&h) != WAIT_OBJECT_0 {
            return Err(fail("normal"));
        }
        release(&h)?;
        println!("\nMUTEX_STAGE=abandonment");
        let mut killed = mutex_spawn(&root, "holder")?;
        signal(&mut killed, "MUTEX_HELD")?;
        killed.0.kill()?;
        killed.0.wait()?;
        if wait(&h) != WAIT_ABANDONED {
            return Err(fail("abandoned"));
        }
        println!("\nMUTEX_STAGE=revalidation");
        let after = snapshot(&first)?;
        if identity(&root)? != expected
            || identity(&directory(&first)?)? != expected
            || before != after
        {
            return Err(fail("revalidation"));
        }
        release(&h)?;
        println!("\nMUTEX_STAGE=ambiguity");
        let uncertain = mutex(&unsure)?;
        let mut interrupted = mutex_spawn(&unsure, "holder")?;
        signal(&mut interrupted, "MUTEX_HELD")?;
        interrupted.0.kill()?;
        interrupted.0.wait()?;
        if wait(&uncertain) != WAIT_ABANDONED {
            return Err(fail("abandoned"));
        }
        if generated_unambiguous(&ambiguous)? {
            return Err(fail("ambiguous-admitted"));
        }
        release(&uncertain)?;
        println!("\nMUTEX_STAGE=complete");
        println!("MUTEX_2804=observed");
        Ok(())
    }
}
