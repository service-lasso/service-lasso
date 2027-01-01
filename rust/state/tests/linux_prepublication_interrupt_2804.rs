#![cfg(target_os = "linux")]
//! Generated prepublication interruption only; no rename or product claim.
use std::{ffi::CString, fs::{self, File, OpenOptions}, io::{self, BufRead, BufReader, Read, Write}, os::unix::{fs::{MetadataExt, OpenOptionsExt}, io::{AsRawFd, FromRawFd}, process::ExitStatusExt}, path::Path, process::{Child, Command, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};
fn held_dir(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(path)?;
    if !f.metadata()?.is_dir() { return Err(io::Error::other("type")); } Ok(f)
}
fn id(f: &File) -> io::Result<(u64,u64)> {
    let m=f.metadata()?; if !m.is_dir() || m.ino()==0 { return Err(io::Error::other("identity")); } Ok((m.dev(),m.ino()))
}
fn same(path: &Path, held: &File) -> io::Result<()> {
    if id(&held_dir(path)?)? != id(held)? { return Err(io::Error::other("identity")); } Ok(())
}
fn names(path: &Path, expected: &[&str]) -> io::Result<()> {
    let mut actual=fs::read_dir(path)?.map(|v|v.map(|e|e.file_name())).collect::<io::Result<Vec<_>>>()?; actual.sort();
    let mut want=expected.iter().map(std::ffi::OsString::from).collect::<Vec<_>>(); want.sort();
    if actual != want { return Err(io::Error::other("namespace")); } Ok(())
}
fn wait_bounded<F>(mut poll: F, deadline: Instant) -> io::Result<std::process::ExitStatus>
where F: FnMut() -> io::Result<Option<std::process::ExitStatus>> {
    loop {
        if Instant::now() >= deadline { return Err(io::Error::other("exit-unverified")); }
        if let Some(status) = poll()? {
            if Instant::now() >= deadline { return Err(io::Error::other("exit-unverified")); }
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
}
struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _=self.0.kill();
            let _=wait_bounded(|| self.0.try_wait(), Instant::now()+Duration::from_secs(5));
        }
    }
}
#[test]
fn bounded_wait_refuses_timeout() {
    assert!(wait_bounded(|| Ok(None), Instant::now()+Duration::from_millis(1)).is_err());
}

fn signal(child: &mut Owned) -> io::Result<()> {
    let out=child.0.stdout.take().ok_or_else(||io::Error::other("pipe"))?;
    let (tx,rx)=mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(out).lines() {
            if line.is_ok_and(|v|v=="STAGE_READY") { let _=tx.send(()); return; }
        }
    });
    rx.recv_timeout(Duration::from_secs(10)).map_err(io::Error::other)
}
#[test]
#[ignore]
fn generated_stage_child() -> io::Result<()> {
    let fd: i32=std::env::var("LASSO_2804_FD").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let dev: u64=std::env::var("LASSO_2804_DEV").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let ino: u64=std::env::var("LASSO_2804_INO").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    if fd<3 || ino==0 { return Err(io::Error::other("capability")); }
    let parent=unsafe { File::from_raw_fd(fd) };
    if id(&parent)? != (dev,ino) { return Err(io::Error::other("identity")); }
    let stage=CString::new("stage").map_err(io::Error::other)?;
    if unsafe { libc::mkdirat(parent.as_raw_fd(),stage.as_ptr(),0o700) } != 0 { return Err(io::Error::last_os_error()); }
    let raw=unsafe { libc::openat(parent.as_raw_fd(),stage.as_ptr(),libc::O_RDONLY|libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC) };
    if raw<0 { return Err(io::Error::last_os_error()); }
    let stage=unsafe { File::from_raw_fd(raw) };
    let sentinel=CString::new("sentinel").map_err(io::Error::other)?;
    let raw=unsafe { libc::openat(stage.as_raw_fd(),sentinel.as_ptr(),libc::O_WRONLY|libc::O_CREAT|libc::O_EXCL|libc::O_NOFOLLOW|libc::O_CLOEXEC,0o600) };
    if raw<0 { return Err(io::Error::last_os_error()); }
    let mut file=unsafe { File::from_raw_fd(raw) }; file.write_all(b"generated-stage")?; file.sync_all()?; drop(file);
    println!("\nSTAGE_READY");
    let mut byte=[0u8;1]; io::stdin().read_exact(&mut byte)?;
    Err(io::Error::other("unexpected-release"))
}

#[test]
fn generated_prepublication_interruption() -> io::Result<()> {
    let root=tempfile::tempdir()?.keep(); // retain fixture on any uncertain failure
    let source=root.join("source"); let dest=root.join("dest");
    fs::create_dir(&source)?; fs::create_dir(&dest)?;
    let root_held=held_dir(&root)?; let source_held=held_dir(&source)?; let dest_held=held_dir(&dest)?;
    let root_id=id(&root_held)?; let source_id=id(&source_held)?; let dest_id=id(&dest_held)?;
    if root_id.0 != source_id.0 || root_id.0 != dest_id.0 { return Err(io::Error::other("volume")); }
    same(&root,&root_held)?; same(&source,&source_held)?; same(&dest,&dest_held)?;
    names(&root,&["dest","source"])?; names(&source,&[])?; names(&dest,&[])?;
    let dup=unsafe { libc::fcntl(source_held.as_raw_fd(),libc::F_DUPFD,3) };
    if dup<0 { return Err(io::Error::last_os_error()); }
    let cap=unsafe { File::from_raw_fd(dup) };
    let child=Command::new(std::env::current_exe()?)
        .args(["--exact","generated_stage_child","--ignored","--nocapture"])
        .env_clear().env("LASSO_2804_FD",dup.to_string()).env("LASSO_2804_DEV",source_id.0.to_string())
        .env("LASSO_2804_INO",source_id.1.to_string())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    drop(cap);
    let mut child=Owned(child);
    signal(&mut child)?;
    if child.0.try_wait()?.is_some() { return Err(io::Error::other("child-exited")); }
    child.0.kill()?;
    let status=wait_bounded(|| child.0.try_wait(), Instant::now()+Duration::from_secs(10))?;
    if status.signal()!=Some(libc::SIGKILL) { return Err(io::Error::other("child-exit")); }
    if id(&root_held)? != root_id || id(&source_held)? != source_id || id(&dest_held)? != dest_id {
        return Err(io::Error::other("identity"));
    }
    same(&root,&root_held)?; same(&source,&source_held)?; same(&dest,&dest_held)?;
    names(&root,&["dest","source"])?; names(&source,&["stage"])?; names(&dest,&[])?;
    let stage=source.join("stage"); let stage_held=held_dir(&stage)?; same(&stage,&stage_held)?;
    names(&stage,&["sentinel"])?;
    let sentinel=stage.join("sentinel"); let m=fs::symlink_metadata(&sentinel)?;
    if !m.is_file() || m.file_type().is_symlink() || m.nlink()!=1 || fs::read(&sentinel)? != b"generated-stage" {
        return Err(io::Error::other("sentinel"));
    }
    // Exclusive generated-runner premise; uncertainty above retains the fixture.
    same(&stage,&stage_held)?; fs::remove_file(&sentinel)?; fs::remove_dir(&stage)?;
    same(&source,&source_held)?; same(&dest,&dest_held)?; fs::remove_dir(&source)?; fs::remove_dir(&dest)?;
    same(&root,&root_held)?; fs::remove_dir(&root)?;
    println!("\nPREPUBLICATION_INTERRUPT=observed;during_rename=unavailable");
    Ok(())
}
