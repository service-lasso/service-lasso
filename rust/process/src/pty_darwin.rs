// Dormant Darwin backend. Included only by the Darwin qualification tests until admitted.
use super::{command, Tree};
use lasso_process::{failure, LaunchSpec};
#[cfg(test)]
use std::sync::atomic::AtomicU8;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Eof,
    Abandoned,
    Failed,
}
#[derive(Default)]
struct Buffer {
    bytes: VecDeque<u8>,
    dropped: u64,
    end: Option<End>,
}
impl Drop for Buffer {
    fn drop(&mut self) {
        self.bytes.make_contiguous().fill(0);
    }
}
/// Original master and a joined, bounded capture owner. No process adoption API.
pub struct Pty {
    master: File,
    capture: Arc<Mutex<Buffer>>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    input_uncertain: bool,
    #[cfg(test)]
    fail_reader: Arc<AtomicU8>,
}
fn size(rows: u16, cols: u16) -> io::Result<libc::winsize> {
    if !(1..=1000).contains(&rows) || !(1..=1000).contains(&cols) {
        return Err(failure("invalid Darwin terminal dimensions"));
    }
    Ok(libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    })
}
/// Apple documents this clock as including system sleep. Never wall-clock leases.
pub fn elapsed_clock() -> io::Result<Duration> {
    let mut value: libc::timespec = unsafe { std::mem::zeroed() };
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut value) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if value.tv_sec < 0 || !(0..1_000_000_000).contains(&value.tv_nsec) {
        return Err(failure("invalid Darwin elapsed clock"));
    }
    Ok(Duration::new(value.tv_sec as u64, value.tv_nsec as u32))
}
fn capture(
    mut reader: File,
    sink: Arc<Mutex<Buffer>>,
    stop: Arc<AtomicBool>,
    capacity: usize,
    #[cfg(test)] fail_reader: Arc<AtomicU8>,
) {
    let mut bytes = [0; 4096];
    let end = loop {
        if stop.load(Ordering::Acquire) {
            break End::Abandoned;
        }
        #[cfg(test)]
        if fail_reader.load(Ordering::Acquire) == 1 {
            // Isolated qualification fault: move ownership before closing exactly
            // once. No File remains capable of closing a reused descriptor.
            use std::os::fd::IntoRawFd;
            let descriptor = reader.into_raw_fd();
            let closed = unsafe { libc::close(descriptor) };
            let mut invalid = libc::pollfd {
                fd: descriptor,
                events: libc::POLLIN,
                revents: 0,
            };
            let observed = unsafe { libc::poll(&mut invalid, 1, 0) };
            let confirmed = closed == 0 && observed == 1 && invalid.revents & libc::POLLNVAL != 0;
            fail_reader.store(if confirmed { 2 } else { 3 }, Ordering::Release);
            break End::Failed;
        }
        let mut poll = libc::pollfd {
            fd: reader.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut poll, 1, 50) };
        if result < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break End::Failed;
        }
        if result == 0 {
            continue;
        }
        if poll.revents & libc::POLLNVAL != 0 {
            break End::Failed;
        }
        match reader.read(&mut bytes) {
            Ok(0) => break End::Eof,
            Ok(n) => {
                let Ok(mut ring) = sink.lock() else {
                    break End::Failed;
                };
                for byte in &bytes[..n] {
                    if ring.bytes.len() == capacity {
                        ring.bytes.pop_front();
                        ring.dropped = ring.dropped.saturating_add(1);
                    }
                    ring.bytes.push_back(*byte);
                }
                bytes[..n].fill(0);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                if poll.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
                    break End::Failed;
                }
                continue;
            }
            // Darwin PTY master may report EIO after the last slave closes.
            Err(e) if e.raw_os_error() == Some(libc::EIO) => break End::Eof,
            Err(_) => break End::Failed,
        }
    };
    bytes.fill(0);
    if let Ok(mut ring) = sink.lock() {
        ring.end = Some(end);
    }
}
impl Pty {
    pub fn spawn(spec: &LaunchSpec, rows: u16, cols: u16) -> io::Result<(Tree, Self)> {
        spec.validate()?;
        if spec.health.is_some() || !spec.ports.is_empty() {
            return Err(failure("unsupported Darwin terminal health policy"));
        }
        let mut dimensions = size(rows, cols)?;
        let (mut master, mut slave) = (-1, -1);
        if unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut dimensions,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        let master = unsafe { File::from_raw_fd(master) };
        let slave = unsafe { File::from_raw_fd(slave) };
        for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) }
                < 0
        {
            return Err(io::Error::last_os_error());
        }
        let reader = master.try_clone()?;
        let mut cmd = command(spec);
        cmd.stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        unsafe {
            cmd.pre_exec(|| {
                // Original unreaped child remains the existing Tree's PGID authority.
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY.into(), 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        let darwin_dead = super::darwin_dead::Identity::after_new_session(&child);
        let tree = Tree {
            child,
            signaled: false,
            finished: false,
            darwin_dead,
        };
        let sink = Arc::new(Mutex::new(Buffer::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (capture_sink, capture_stop, capacity) =
            (sink.clone(), stop.clone(), spec.log_capacity);
        #[cfg(test)]
        let fail_reader = Arc::new(AtomicU8::new(0));
        #[cfg(test)]
        let reader_fault = fail_reader.clone();
        let worker = thread::Builder::new()
            .name("darwin-terminal-capture".into())
            .spawn(move || {
                capture(
                    reader,
                    capture_sink,
                    capture_stop,
                    capacity,
                    #[cfg(test)]
                    reader_fault,
                )
            })?;
        Ok((
            tree,
            Self {
                master,
                capture: sink,
                stop,
                reader: Some(worker),
                input_uncertain: false,
                #[cfg(test)]
                fail_reader,
            },
        ))
    }
    #[cfg(test)]
    pub fn fail_reader_for_qualification(&self) {
        self.fail_reader.store(1, Ordering::Release);
    }
    #[cfg(test)]
    pub fn reader_failure_confirmed(&self) -> bool {
        self.fail_reader.load(Ordering::Acquire) == 2
    }
    /// Destructive private bytes; ordinary process snapshots do not call this.
    pub fn read(&self) -> io::Result<(Vec<u8>, u64, bool)> {
        let mut ring = self
            .capture
            .lock()
            .map_err(|_| failure("Darwin capture owner failed"))?;
        if matches!(ring.end, Some(End::Failed | End::Abandoned)) {
            return Err(failure("Darwin capture unavailable"));
        }
        Ok((
            ring.bytes.drain(..).collect(),
            std::mem::take(&mut ring.dropped),
            ring.end == Some(End::Eof),
        ))
    }
    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        let requested = size(rows, cols)?;
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &requested) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut observed: libc::winsize = unsafe { std::mem::zeroed() };
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCGWINSZ, &mut observed) } < 0 {
            return Err(io::Error::last_os_error());
        }
        if observed.ws_row != rows || observed.ws_col != cols {
            return Err(failure("Darwin size unconfirmed"));
        }
        Ok(())
    }
    fn input_bound(&mut self, bytes: &[u8], maximum: usize) -> io::Result<()> {
        if bytes.is_empty() || bytes.len() > maximum || self.input_uncertain {
            return Err(failure("Darwin input refused"));
        }
        // Exactly one native write. Any error/partial result quarantines this owner.
        self.input_uncertain = true;
        match self.master.write(bytes) {
            Ok(n) if n == bytes.len() => {
                self.input_uncertain = false;
                Ok(())
            }
            Ok(_) => Err(failure("incomplete Darwin terminal write")),
            Err(e) => Err(e),
        }
    }
    pub fn input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.input_bound(bytes, 4096)
    }
    pub fn input_v2(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.input_bound(bytes, 48000)
    }
    /// Requires actual EOF, generally after the caller positively stops its Tree.
    pub fn finish_capture(&mut self, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        while self.reader.as_ref().is_some_and(|r| !r.is_finished()) {
            if Instant::now() >= deadline {
                return Err(failure("Darwin capture drain unconfirmed"));
            }
            thread::sleep(Duration::from_millis(5));
        }
        if let Some(reader) = self.reader.take() {
            reader
                .join()
                .map_err(|_| failure("Darwin capture owner panicked"))?;
        }
        let ring = self
            .capture
            .lock()
            .map_err(|_| failure("Darwin capture owner failed"))?;
        if ring.end != Some(End::Eof) {
            return Err(failure("Darwin capture did not reach EOF"));
        }
        Ok(())
    }
}
impl Drop for Pty {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
pub fn dead_original_alone_for_qualification(tree: &Tree) -> bool {
    tree.darwin_dead
        .as_ref()
        .is_some_and(|identity| identity.dead_original_alone(&tree.child))
}
#[cfg(test)]
pub fn mismatched_identity_refused_for_qualification(tree: &Tree) -> bool {
    tree.darwin_dead
        .as_ref()
        .is_some_and(|identity| identity.mismatches_refused(&tree.child))
}
#[cfg(test)]
pub fn foreign_original_refused_for_qualification(original: &Tree, foreign: &Tree) -> bool {
    foreign
        .darwin_dead
        .as_ref()
        .is_some_and(|identity| !identity.dead_original_alone(&original.child))
}
