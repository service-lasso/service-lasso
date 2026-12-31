//! Injected only into a generated gateway overlay for #2723.
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
static CHANNEL: OnceLock<Mutex<(UnixStream, [u8; 32])>> = OnceLock::new();
pub fn initialize() -> anyhow::Result<()> {
    let flags = unsafe { libc::fcntl(3, libc::F_GETFD) };
    anyhow::ensure!(flags >= 0, "fixture channel unavailable");
    anyhow::ensure!(unsafe { libc::fcntl(3, libc::F_SETFD, flags | libc::FD_CLOEXEC) } == 0, "fixture channel fence unavailable");
    let fenced = unsafe { libc::fcntl(3, libc::F_GETFD) };
    anyhow::ensure!(fenced >= 0 && fenced & libc::FD_CLOEXEC != 0, "fixture channel fence unavailable");
    let mut socket = unsafe { UnixStream::from_raw_fd(3) };
    socket.peer_addr()?;
    socket.set_read_timeout(Some(Duration::from_secs(20)))?;
    socket.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut token = [0; 32];
    socket.read_exact(&mut token)?;
    anyhow::ensure!(token != [0; 32], "fixture authentication unavailable");
    CHANNEL.set(Mutex::new((socket, token))).map_err(|_| anyhow::anyhow!("fixture channel already initialized"))?;
    Ok(())
}
pub fn observe(phase: &str) {
    if phase != "ownership_persisted" { return; }
    let result = (|| -> std::io::Result<()> {
        let mut channel = CHANNEL.get().ok_or_else(|| std::io::Error::other("fixture channel unavailable"))?.lock().map_err(|_| std::io::Error::other("fixture channel unavailable"))?;
        let token = channel.1;
        channel.0.write_all(&token)?;
        let mut unexpected = [0u8; 1];
        let _ = channel.0.read(&mut unexpected)?;
        Err(std::io::Error::other("fixture actor was not stopped"))
    })();
    let _ = result;
    std::process::exit(1);
}
