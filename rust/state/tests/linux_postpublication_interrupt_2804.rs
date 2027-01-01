#![cfg(target_os = "linux")]
//! Generated postpublication interruption only; no durability or product claim.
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

fn signals(child: &mut Owned) -> io::Result<mpsc::Receiver<String>> {
    let out=child.0.stdout.take().ok_or_else(||io::Error::other("pipe"))?;
    let (tx,rx)=mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(out).lines() {
            match line {
                Ok(value) if value=="STAGE_READY" || value=="PUBLISHED" => { if tx.send(value).is_err() { return; } },
                Ok(value) if value.is_empty() || value == "running 1 test" || value == "test generated_stage_child ... " => (),
                Ok(_) => { let _=tx.send("invalid".into()); return; },
                Err(_) => return,
            }
        }
    });
    Ok(rx)
}
fn expect(rx: &mpsc::Receiver<String>, expected: &str) -> io::Result<()> {
    if rx.recv_timeout(Duration::from_secs(10)).map_err(io::Error::other)? != expected {
        return Err(io::Error::other("phase"));
    }
    Ok(())
}

#[test]
#[ignore]
fn generated_stage_child() -> io::Result<()> {
    let fd: i32=std::env::var("LASSO_2804_FD").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let dev: u64=std::env::var("LASSO_2804_DEV").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let ino: u64=std::env::var("LASSO_2804_INO").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let dest_fd: i32=std::env::var("LASSO_2804_DEST_FD").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let dest_dev: u64=std::env::var("LASSO_2804_DEST_DEV").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    let dest_ino: u64=std::env::var("LASSO_2804_DEST_INO").map_err(io::Error::other)?.parse().map_err(io::Error::other)?;
    if fd<3 || dest_fd<3 || fd==dest_fd || ino==0 || dest_ino==0 { return Err(io::Error::other("capability")); }
    let parent=unsafe { File::from_raw_fd(fd) };
    if id(&parent)? != (dev,ino) { return Err(io::Error::other("identity")); }
    let dest=unsafe { File::from_raw_fd(dest_fd) };
    if id(&dest)? != (dest_dev,dest_ino) || dev != dest_dev { return Err(io::Error::other("identity")); }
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
    if byte != *b"p" { return Err(io::Error::other("phase")); }
    let old=CString::new("stage").map_err(io::Error::other)?;
    let new=CString::new("published").map_err(io::Error::other)?;
    if unsafe { libc::renameat2(parent.as_raw_fd(),old.as_ptr(),dest.as_raw_fd(),new.as_ptr(),libc::RENAME_NOREPLACE) } != 0 {
        return Err(io::Error::last_os_error());
    }
    println!("\nPUBLISHED");
    io::stdin().read_exact(&mut byte)?;
    Err(io::Error::other("unexpected-release"))
}

#[test]
fn generated_postpublication_interruption() -> io::Result<()> {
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
    let dest_dup=unsafe { libc::fcntl(dest_held.as_raw_fd(),libc::F_DUPFD,3) };
    if dest_dup<0 { return Err(io::Error::last_os_error()); }
    let dest_cap=unsafe { File::from_raw_fd(dest_dup) };
    let child=Command::new(std::env::current_exe()?)
        .args(["--exact","generated_stage_child","--ignored","--nocapture"])
        .env_clear().env("LASSO_2804_FD",dup.to_string()).env("LASSO_2804_DEV",source_id.0.to_string())
        .env("LASSO_2804_INO",source_id.1.to_string())
        .env("LASSO_2804_DEST_FD",dest_dup.to_string()).env("LASSO_2804_DEST_DEV",dest_id.0.to_string())
        .env("LASSO_2804_DEST_INO",dest_id.1.to_string())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    drop(cap); drop(dest_cap);
    let mut child=Owned(child);
    let events=signals(&mut child)?;
    expect(&events,"STAGE_READY")?;
    let stage=source.join("stage"); let stage_held=held_dir(&stage)?; let stage_id=id(&stage_held)?;
    same(&stage,&stage_held)?; names(&stage,&["sentinel"])?;
    if fs::read(stage.join("sentinel"))? != b"generated-stage" { return Err(io::Error::other("sentinel")); }
    child.0.stdin.as_mut().ok_or_else(||io::Error::other("pipe"))?.write_all(b"p")?;
    expect(&events,"PUBLISHED")?;
    if child.0.try_wait()?.is_some() { return Err(io::Error::other("child-exited")); }
    child.0.kill()?;
    let status=wait_bounded(|| child.0.try_wait(), Instant::now()+Duration::from_secs(10))?;
    if status.signal()!=Some(libc::SIGKILL) { return Err(io::Error::other("child-exit")); }
    if id(&root_held)? != root_id || id(&source_held)? != source_id || id(&dest_held)? != dest_id {
        return Err(io::Error::other("identity"));
    }
    same(&root,&root_held)?; same(&source,&source_held)?; same(&dest,&dest_held)?;
    names(&root,&["dest","source"])?; names(&source,&[])?; names(&dest,&["published"])?;
    let published=dest.join("published"); same(&published,&stage_held)?;
    if id(&stage_held)? != stage_id { return Err(io::Error::other("identity")); }
    names(&published,&["sentinel"])?;
    let sentinel=published.join("sentinel"); let m=fs::symlink_metadata(&sentinel)?;
    if !m.is_file() || m.file_type().is_symlink() || m.nlink()!=1 || fs::read(&sentinel)? != b"generated-stage" {
        return Err(io::Error::other("sentinel"));
    }
    // Exclusive generated-runner premise; uncertainty above retains the fixture.
    same(&published,&stage_held)?; fs::remove_file(&sentinel)?; fs::remove_dir(&published)?;
    same(&source,&source_held)?; same(&dest,&dest_held)?; fs::remove_dir(&source)?; fs::remove_dir(&dest)?;
    same(&root,&root_held)?; fs::remove_dir(&root)?;
    println!("\nPOSTPUBLICATION_INTERRUPT=observed;during_rename=unavailable");
    Ok(())
}
