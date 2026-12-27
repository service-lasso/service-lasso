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
    last_activity: u64,
}
pub struct Pty {
    master: File,
    capture: Arc<Mutex<Buffer>>,
    started: u64,
    complete: std::sync::mpsc::Receiver<bool>,
}
// Monotonic including suspend: sleeping the host cannot extend authority.
fn ticks() -> io::Result<u64> {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if t.tv_sec < 0 || !(0..1_000_000_000).contains(&t.tv_nsec) {
        return Err(failure("invalid terminal clock"));
    }
    (t.tv_sec as u64)
        .checked_mul(1000)
        .and_then(|s| s.checked_add(t.tv_nsec as u64 / 1_000_000))
        .ok_or_else(|| failure("terminal clock exhausted"))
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
        let started = ticks()?;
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
            finished: false,
        };
        let capture = Arc::new(Mutex::new(Buffer {
            last_activity: ticks()?,
            ..Buffer::default()
        }));
        let sink = capture.clone();
        let capacity = spec.log_capacity;
        let (done, complete) = std::sync::mpsc::sync_channel(1);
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
                        match ticks() {
                            Ok(now) => ring.last_activity = now,
                            Err(_) => {
                                ring.failed = true;
                                break;
                            }
                        }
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
            let success = sink.lock().is_ok_and(|buffer| !buffer.failed);
            let _ = done.send(success);
        })?;
        Ok((
            tree,
            Self {
                master,
                capture,
                started,
                complete,
            },
        ))
    }
    pub fn status(&self) -> io::Result<lasso_process::TerminalStatus> {
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCGWINSZ, &mut size) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let capture = self
            .capture
            .lock()
            .map_err(|_| failure("terminal clock custody unavailable"))?;
        let now = ticks()?;
        Ok(lasso_process::TerminalStatus {
            rows: size.ws_row,
            cols: size.ws_col,
            age_ms: now
                .checked_sub(self.started)
                .ok_or_else(|| failure("terminal clock regressed"))?,
            idle_ms: now
                .checked_sub(capture.last_activity)
                .ok_or_else(|| failure("terminal activity regressed"))?,
        })
    }
    fn activity(&self) -> io::Result<()> {
        self.capture
            .lock()
            .map_err(|_| failure("terminal clock custody unavailable"))?
            .last_activity = ticks()?;
        Ok(())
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
    /// Called only after the existing owner has confirmed descendant teardown.
    pub fn finish_capture(&mut self) -> io::Result<(Vec<u8>, u64)> {
        if self
            .complete
            .recv_timeout(std::time::Duration::from_secs(2))
            .ok()
            != Some(true)
        {
            return Err(failure("terminal capture closure unconfirmed"));
        }
        self.read()
    }
    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        let dimensions = size(rows, cols)?;
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &dimensions) } < 0 {
            return Err(io::Error::last_os_error());
        }
        self.activity()
    }
    pub fn input_v2(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !(1..=48_000).contains(&bytes.len()) {
            return Err(failure("invalid terminal v2 input length"));
        }
        self.activity()?;
        bounded_v2_input(&mut self.master, bytes)
    }
    pub fn input(&mut self, bytes: &[u8]) -> io::Result<()> {
        validate_input(bytes)?;
        if self.master.write(bytes)? != bytes.len() {
            return Err(failure("incomplete terminal write"));
        }
        self.activity()
    }
}

/// The master is nonblocking. One frame may require multiple kernel writes, but
/// no caller retries an acknowledged prefix after this bounded attempt fails.
fn bounded_v2_input(master: &mut File, bytes: &[u8]) -> io::Result<()> {
    if !(1..=48_000).contains(&bytes.len()) {
        return Err(failure("invalid terminal v2 input length"));
    }
    let end = std::time::Instant::now() + std::time::Duration::from_millis(400);
    let boot_end = ticks()?
        .checked_add(400)
        .ok_or_else(|| failure("terminal clock exhausted"))?;
    let mut written = 0;
    while written < bytes.len() {
        if std::time::Instant::now() >= end || ticks()? >= boot_end {
            return Err(failure("terminal v2 write deadline"));
        }
        match master.write(&bytes[written..]) {
            Ok(0) => return Err(failure("terminal v2 write closed")),
            Ok(count) => written += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let left = end.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Err(failure("terminal v2 write deadline"));
                }
                let mut poll = libc::pollfd {
                    fd: master.as_raw_fd(),
                    events: libc::POLLOUT,
                    revents: 0,
                };
                let result =
                    unsafe { libc::poll(&mut poll, 1, left.as_millis().min(20) as i32 + 1) };
                if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    return Err(io::Error::last_os_error());
                }
                if result > 0
                    && poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
                {
                    return Err(failure("terminal v2 peer unavailable"));
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod v2_tests {
    use super::*;
    use std::time::{Duration, Instant};
    fn pair() -> (File, File) {
        let (mut a, mut b) = (-1, -1);
        assert_eq!(
            unsafe {
                libc::openpty(
                    &mut a,
                    &mut b,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                )
            },
            0
        );
        let master = unsafe { File::from_raw_fd(a) };
        let slave = unsafe { File::from_raw_fd(b) };
        let mut mode: libc::termios = unsafe { std::mem::zeroed() };
        assert_eq!(unsafe { libc::tcgetattr(b, &mut mode) }, 0);
        unsafe { libc::cfmakeraw(&mut mode) };
        assert_eq!(unsafe { libc::tcsetattr(b, libc::TCSANOW, &mode) }, 0);
        for fd in [a, b] {
            assert_eq!(
                unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) },
                0
            );
        }
        (master, slave)
    }
    fn payload() -> Vec<u8> {
        (0..48_000).map(|n| (n % 251) as u8).collect()
    }
    #[test]
    fn v2_real_pty_full_frame_arrives_once_in_order() {
        let (mut master, mut slave) = pair();
        let bytes = payload();
        let expected = bytes.clone();
        let reader = std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(2);
            let mut got = Vec::new();
            let mut chunk = [0; 4096];
            while got.len() < expected.len() {
                match slave.read(&mut chunk) {
                    Ok(0) => panic!("early closure"),
                    Ok(n) => got.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => panic!("{e}"),
                }
                assert!(Instant::now() < end);
            }
            assert_eq!(got, expected);
        });
        bounded_v2_input(&mut master, &bytes).unwrap();
        reader.join().unwrap();
    }
    #[test]
    fn v2_real_backpressure_returns_failure_after_one_ordered_prefix() {
        let (mut master, mut slave) = pair();
        let bytes = payload();
        let start = Instant::now();
        assert!(bounded_v2_input(&mut master, &bytes).is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
        let mut got = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            match slave.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => got.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => panic!("{e}"),
            }
        }
        assert!(!got.is_empty() && got.len() < bytes.len());
        assert_eq!(got, bytes[..got.len()]);
        assert!(bounded_v2_input(&mut master, &[]).is_err());
        assert!(bounded_v2_input(&mut master, &vec![0; 48_001]).is_err());
    }
    #[test]
    fn v2_peer_interruption_never_reports_complete() {
        let (mut master, slave) = pair();
        let start = Instant::now();
        let peer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(slave)
        });
        assert!(bounded_v2_input(&mut master, &payload()).is_err());
        peer.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
    }
    #[test]
    fn final_capture_refuses_failed_missing_and_unconfirmed_reader_closure() {
        for mode in 0..3 {
            let (master, _slave) = pair();
            let (sender, complete) = std::sync::mpsc::sync_channel(1);
            let mut sender = Some(sender);
            if mode == 0 {
                sender.as_ref().unwrap().send(false).unwrap();
            }
            if mode == 1 {
                sender.take();
            }
            let mut pty = Pty {
                master,
                complete,
                started: 0,
                capture: Arc::new(Mutex::new(Buffer {
                    bytes: b"private-unconfirmed-tail".iter().copied().collect(),
                    ..Buffer::default()
                })),
            };
            let start = Instant::now();
            assert!(pty.finish_capture().is_err());
            assert!(start.elapsed() < Duration::from_secs(3));
            assert_eq!(pty.read().unwrap().0, b"private-unconfirmed-tail");
        }
    }
}
