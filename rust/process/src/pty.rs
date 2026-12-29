//! Linux PTY owned exclusively by the process custodian.
use super::{command, Tree};
use lasso_process::{
    failure,
    terminal::{dimensions, validate_input},
    LaunchSpec,
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    sync::{Arc, Mutex},
    thread,
};

#[derive(Default)]
struct Buffer {
    bytes: VecDeque<u8>,
    dropped: u64,
    failed: bool,
}
pub struct Pty {
    master: File,
    capture: Arc<Mutex<Buffer>>,
}
fn size(rows: u16, cols: u16) -> io::Result<libc::winsize> {
    dimensions(rows, cols)?;
    Ok(libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    })
}
impl Pty {
    pub fn spawn(spec: &LaunchSpec, rows: u16, cols: u16) -> io::Result<(Tree, Self)> {
        if spec.health.is_some() || !spec.ports.is_empty() {
            return Err(failure("unsupported terminal health policy"));
        }
        let winsize = size(rows, cols)?;
        let (mut master, mut slave) = (-1, -1);
        // Both output descriptors are initialized on success. This custodian only
        // spawns one tree and marks both ends close-on-exec before launching it.
        if unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                &winsize,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        let master = unsafe { File::from_raw_fd(master) };
        let slave = unsafe { File::from_raw_fd(slave) };
        for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
            if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        if unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut reader = master.try_clone()?;
        let mut cmd = command(spec);
        cmd.stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        // Only async-signal-safe syscalls between fork and exec. setsid pins
        // the child's group to its own PID as required by Tree::stop.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let tree = Tree {
            child: cmd.spawn()?,
            signaled: false,
            dispatch_accepted: false,
            finished: false,
        };
        let capture = Arc::new(Mutex::new(Buffer::default()));
        let sink = capture.clone();
        let capacity = spec.log_capacity;
        thread::Builder::new().spawn(move || {
            let mut buf = [0; 4096];
            loop {
                let mut poll = libc::pollfd {
                    fd: reader.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                if unsafe { libc::poll(&mut poll, 1, -1) } < 0 {
                    if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    sink.lock().unwrap().failed = true;
                    break;
                }
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut ring = sink.lock().unwrap();
                        for byte in &buf[..n] {
                            if ring.bytes.len() == capacity {
                                ring.bytes.pop_front();
                                ring.dropped = ring.dropped.saturating_add(1);
                            }
                            ring.bytes.push_back(*byte);
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) =>
                    {
                        continue
                    }
                    Err(e) => {
                        if e.raw_os_error() != Some(libc::EIO) {
                            sink.lock().unwrap().failed = true;
                        }
                        break;
                    }
                }
            }
        })?;
        Ok((tree, Self { master, capture }))
    }
    pub fn read(&self) -> io::Result<(Vec<u8>, u64)> {
        let mut ring = self.capture.lock().unwrap();
        if ring.failed {
            return Err(failure("terminal capture failed"));
        }
        Ok((
            ring.bytes.drain(..).collect(),
            std::mem::take(&mut ring.dropped),
        ))
    }
    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        let dimensions = size(rows, cols)?;
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &dimensions) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn input(&mut self, bytes: &[u8]) -> io::Result<()> {
        validate_input(bytes)?;
        if self.master.write(bytes)? != bytes.len() {
            return Err(failure("incomplete terminal write"));
        }
        Ok(())
    }
}
