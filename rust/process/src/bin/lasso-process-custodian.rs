#[path = "../custody.rs"]
mod custody;
#[cfg(target_os = "linux")]
#[path = "../direct.rs"]
mod direct;
use custody::Tree;
use lasso_process::output::{Capture, Stream};
use lasso_process::{read_frame, write_frame, Reply, Request, Snapshot, StopWitness};
use std::{
    collections::VecDeque,
    io::{self, BufReader, Read},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
struct Ring {
    combined: Arc<Mutex<Capture>>,
    bytes: VecDeque<u8>,
    capacity: usize,
    dropped: u64,
}
impl Ring {
    fn append(&mut self, bytes: &[u8]) {
        for b in bytes {
            if self.bytes.len() == self.capacity {
                self.bytes.pop_front();
                self.dropped = self.dropped.saturating_add(1);
            }
            self.bytes.push_back(*b);
        }
    }
}
fn capture(
    mut input: impl Read + Send + 'static,
    capacity: usize,
    combined: Arc<Mutex<Capture>>,
    stream: Stream,
) -> (Arc<Mutex<Ring>>, mpsc::Receiver<bool>) {
    let ring = Arc::new(Mutex::new(Ring {
        combined: combined.clone(),
        bytes: VecDeque::new(),
        capacity,
        dropped: 0,
    }));
    let output = ring.clone();
    let (done, completed) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut buffer = [0; 4096];
        loop {
            match input.read(&mut buffer) {
                Ok(0) => {
                    combined.lock().unwrap().finish(stream, true);
                    let _ = done.send(true);
                    break;
                }
                Err(_) => {
                    combined.lock().unwrap().finish(stream, false);
                    let _ = done.send(false);
                    break;
                }
                Ok(n) => {
                    output.lock().unwrap().append(&buffer[..n]);
                    combined.lock().unwrap().append(stream, &buffer[..n]);
                }
            }
        }
    });
    (ring, completed)
}
fn capture_failure_phase(
    stream: Stream,
    result: Result<bool, mpsc::RecvTimeoutError>,
) -> Option<&'static str> {
    Some(match (stream, result) {
        (_, Ok(true)) => return None,
        (Stream::Stdout, Ok(false)) => "stdout EOF unconfirmed",
        (Stream::Stderr, Ok(false)) => "stderr EOF unconfirmed",
        (Stream::Stdout, Err(mpsc::RecvTimeoutError::Timeout)) => "stdout EOF deadline",
        (Stream::Stderr, Err(mpsc::RecvTimeoutError::Timeout)) => "stderr EOF deadline",
        (Stream::Stdout, Err(mpsc::RecvTimeoutError::Disconnected)) => {
            "stdout EOF acknowledgment missing"
        }
        (Stream::Stderr, Err(mpsc::RecvTimeoutError::Disconnected)) => {
            "stderr EOF acknowledgment missing"
        }
    })
}
fn snapshot(
    tree: &mut Tree,
    out: &Arc<Mutex<Ring>>,
    err: &Arc<Mutex<Ring>>,
) -> io::Result<Snapshot> {
    // Never reap Unix leader before killing group: retain authority even if leader
    // exits while descendants still hold inherited output descriptors.
    let (status, exit_code) = running(tree)?;
    let o = out.lock().unwrap();
    let e = err.lock().unwrap();
    let window = o.combined.lock().unwrap().snapshot();
    Ok(Snapshot {
        stop_witness: None,
        direct: None,
        output: Some(window),
        pid: tree.child().id(),
        running: status,
        exit_code,
        stdout: o.bytes.iter().copied().collect(),
        stderr: e.bytes.iter().copied().collect(),
        stdout_dropped: o.dropped,
        stderr_dropped: e.dropped,
    })
}
#[cfg(unix)]
fn running(tree: &mut Tree) -> io::Result<(bool, Option<i32>)> {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            tree.child().id(),
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { info.si_pid() } == 0 {
        Ok((true, None))
    } else {
        Ok((
            false,
            (info.si_code == libc::CLD_EXITED).then(|| unsafe { info.si_status() }),
        ))
    }
}
#[cfg(windows)]
fn running(tree: &mut Tree) -> io::Result<(bool, Option<i32>)> {
    match tree.child().try_wait()? {
        None => Ok((true, None)),
        Some(status) => Ok((false, status.code())),
    }
}
fn run() -> io::Result<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        loop {
            let request = read_frame(&mut reader)
                .and_then(|v| serde_json::from_slice::<Request>(&v).map_err(Into::into));
            let failed = request.is_err();
            if tx.send(request).is_err() || failed {
                break;
            }
        }
    });
    #[cfg(target_os = "linux")]
    let mut terminal_size = None;
    #[cfg(target_os = "linux")]
    let mut interactive = false;
    let spec = match rx.recv_timeout(Duration::from_secs(5)) {
        #[cfg(target_os = "linux")]
        Ok(Ok(Request::LaunchDirect(spec))) => {
            interactive = true;
            spec
        }
        Ok(Ok(Request::Launch(spec))) => spec,
        #[cfg(target_os = "linux")]
        Ok(Ok(Request::LaunchTerminal(spec, rows, cols))) => {
            terminal_size = Some((rows, cols));
            spec
        }
        _ => return Err(io::Error::other("missing launch")),
    };
    spec.validate()?;
    let lease = match &spec.lease_path {
        Some(path) => Some(lease(path)?),
        None => None,
    };
    #[cfg(target_os = "linux")]
    if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    #[cfg(target_os = "linux")]
    let (tree, mut terminal) = match terminal_size {
        Some((rows, cols)) => {
            let (tree, pty) = custody::pty::Pty::spawn(&spec, rows, cols)?;
            (tree, Some(pty))
        }
        None if interactive => (
            Tree::spawn_with_input(&spec, std::process::Stdio::piped())?,
            None,
        ),
        None => (Tree::spawn(&spec)?, None),
    };
    #[cfg(not(target_os = "linux"))]
    let tree = Tree::spawn(&spec)?;
    let mut active = ActiveCustody {
        tree,
        lease,
        marker_retired: false,
    };
    #[cfg(target_os = "linux")]
    let mut channel = if interactive {
        active.tree.child().stdin.take()
    } else {
        None
    };
    let combined = Arc::new(Mutex::new(Capture::new()));
    #[cfg(target_os = "linux")]
    if terminal.is_some() {
        combined.lock().unwrap().invalidate_counts();
    }
    let (out, out_done) = capture(
        active.tree.child().stdout.take().map_or_else(
            || Box::new(io::empty()) as Box<dyn Read + Send>,
            |pipe| Box::new(pipe),
        ),
        spec.log_capacity,
        combined.clone(),
        Stream::Stdout,
    );
    let (err, err_done) = capture(
        active.tree.child().stderr.take().map_or_else(
            || Box::new(io::empty()) as Box<dyn Read + Send>,
            |pipe| Box::new(pipe),
        ),
        spec.log_capacity,
        combined,
        Stream::Stderr,
    );
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    write_frame(
        &mut writer,
        &Reply {
            snapshot: Some(snapshot(&mut active.tree, &out, &err)?),
            error: None,
        },
    )?;
    loop {
        match rx.recv() {
            #[cfg(target_os = "linux")]
            Ok(Ok(Request::Direct(input))) => {
                let mut state = snapshot(&mut active.tree, &out, &err)?;
                state.direct = Some(if state.running {
                    direct::exchange(&mut channel, input)
                } else {
                    lasso_process::DirectStatus::Unavailable
                });
                write_frame(
                    &mut writer,
                    &Reply {
                        snapshot: Some(state),
                        error: None,
                    },
                )?;
            }
            Ok(Ok(Request::Status)) => write_frame(
                &mut writer,
                &Reply {
                    snapshot: Some(snapshot(&mut active.tree, &out, &err)?),
                    error: None,
                },
            )?,
            Ok(Ok(Request::FinishTask)) => {
                #[cfg(target_os = "linux")]
                if terminal.is_some() {
                    return Err(io::Error::other("task requires pipe capture"));
                }
                let (live, code) = running(&mut active.tree)?;
                if live {
                    return Err(io::Error::other("task has not exited"));
                }
                active.shutdown()?;
                let deadline = Instant::now() + Duration::from_secs(2);
                for completion in [&out_done, &err_done] {
                    if completion
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .ok()
                        != Some(true)
                    {
                        return Err(io::Error::other("task capture closure unconfirmed"));
                    }
                }
                let mut status = snapshot_stopped(&mut active.tree, &out, &err);
                status.exit_code = code;
                write_frame(
                    &mut writer,
                    &Reply {
                        snapshot: Some(status),
                        error: None,
                    },
                )?;
                return Ok(());
            }
            #[cfg(target_os = "linux")]
            Ok(Ok(action @ (Request::Screen | Request::Input(_) | Request::Resize(_, _)))) => {
                let pty = terminal
                    .as_mut()
                    .ok_or_else(|| io::Error::other("terminal not enabled"))?;
                let mut state = snapshot(&mut active.tree, &out, &err)?;
                match action {
                    Request::Screen => (state.stdout, state.stdout_dropped) = pty.read()?,
                    Request::Input(bytes) if state.running => pty.input(&bytes)?,
                    Request::Resize(rows, cols) if state.running => pty.resize(rows, cols)?,
                    _ => return Err(io::Error::other("terminal stopped")),
                }
                write_frame(
                    &mut writer,
                    &Reply {
                        snapshot: Some(state),
                        error: None,
                    },
                )?;
            }
            Ok(Ok(Request::Stop)) => {
                let before = running(&mut active.tree)?;
                active.shutdown()?;
                let after = active.tree.child().try_wait()?;
                let witness = stop_witness(before, after, active.tree.stop_dispatched());
                let deadline = Instant::now() + Duration::from_secs(2);
                for (completion, stream) in
                    [(&out_done, Stream::Stdout), (&err_done, Stream::Stderr)]
                {
                    let result =
                        completion.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                    if let Some(phase) = capture_failure_phase(stream, result) {
                        return Err(io::Error::other(phase));
                    }
                }
                let mut status = snapshot_stopped(&mut active.tree, &out, &err);
                status.running = false;
                status.stop_witness = Some(witness);
                write_frame(
                    &mut writer,
                    &Reply {
                        snapshot: Some(status),
                        error: None,
                    },
                )?;
                return Ok(());
            }
            _ => return active.shutdown(),
        }
    }
}
// The stop response describes the primary process only after custody teardown.
// A previously exited process keeps its observed outcome; a race is never
// projected as a stop when the final platform status cannot distinguish it.
fn stop_witness(
    before: (bool, Option<i32>),
    after: Option<std::process::ExitStatus>,
    dispatched: bool,
) -> StopWitness {
    if !before.0 {
        return match before.1 {
            Some(0) => StopWitness::Exited,
            Some(_) => StopWitness::Crashed,
            None => {
                #[cfg(unix)]
                {
                    StopWitness::Crashed
                }
                #[cfg(not(unix))]
                {
                    StopWitness::Ambiguous
                }
            }
        };
    }
    let Some(status) = after else {
        return StopWitness::Ambiguous;
    };
    if status.code() == Some(0) {
        return StopWitness::Exited;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if status.signal() == Some(libc::SIGKILL) {
            return if dispatched {
                StopWitness::Stopped
            } else {
                StopWitness::Ambiguous
            };
        }
        StopWitness::Crashed
    }
    #[cfg(not(unix))]
    {
        // Count the witnessed live-primary termination dispatch, not a unique sender.
        if status.code() == Some(lasso_process::WINDOWS_STOP_EXIT_CODE as i32) {
            if dispatched {
                StopWitness::Stopped
            } else {
                StopWitness::Ambiguous
            }
        } else {
            StopWitness::Crashed
        }
    }
}
fn snapshot_stopped(tree: &mut Tree, out: &Arc<Mutex<Ring>>, err: &Arc<Mutex<Ring>>) -> Snapshot {
    let o = out.lock().unwrap();
    let e = err.lock().unwrap();
    let window = o.combined.lock().unwrap().snapshot();
    Snapshot {
        stop_witness: None,
        direct: None,
        output: Some(window),
        pid: tree.child().id(),
        running: false,
        exit_code: None,
        stdout: o.bytes.iter().copied().collect(),
        stderr: e.bytes.iter().copied().collect(),
        stdout_dropped: o.dropped,
        stderr_dropped: e.dropped,
    }
}
fn main() {
    if let Err(error) = run() {
        let _ = write_frame(
            &mut io::stdout(),
            &Reply {
                snapshot: None,
                error: Some(error.to_string()),
            },
        );
        std::process::exit(1);
    }
}

fn lease(path: &std::path::Path) -> io::Result<std::fs::File> {
    use fs2::FileExt;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let mut file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("lease must be regular file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 || metadata.uid() != unsafe { libc::geteuid() } {
            return Err(io::Error::other("untrusted lease owner or links"));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("redirected lease refused"));
        }
    }
    file.try_lock_exclusive()?;
    if file.metadata()?.len() != 0 {
        return Err(io::Error::other(
            "dirty service custody marker; safe reconciliation required",
        ));
    }
    use std::io::Write;
    file.write_all(b"active-custody-v1\n")?;
    file.sync_all()?;
    verify_marker(&mut file)?;
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        std::fs::File::open(parent)?.sync_all()?;
    }
    Ok(file)
}

fn verify_marker(file: &mut std::fs::File) -> io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    file.take(19).read_to_end(&mut bytes)?;
    if bytes != b"active-custody-v1\n" {
        return Err(io::Error::other("custody marker verification failed"));
    }
    Ok(())
}

struct ActiveCustody {
    tree: Tree,
    lease: Option<std::fs::File>,
    marker_retired: bool,
}
impl ActiveCustody {
    fn shutdown(&mut self) -> io::Result<()> {
        self.tree
            .stop()
            .map_err(|_| io::Error::other("process tree teardown unconfirmed"))?;
        if let Some(lease) = &mut self.lease {
            if self.marker_retired {
                return Ok(());
            }
            verify_marker(lease)
                .map_err(|_| io::Error::other("custody marker verification unconfirmed"))?;
            lease
                .set_len(0)
                .map_err(|_| io::Error::other("custody marker truncation unconfirmed"))?;
            lease
                .sync_all()
                .map_err(|_| io::Error::other("custody marker sync unconfirmed"))?;
            self.marker_retired = true;
        }
        Ok(())
    }
}
impl Drop for ActiveCustody {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod teardown_diagnostic_tests {
    use super::*;
    #[test]
    fn marker_readback_rejects_changed_bytes() {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"active-custody-v1\n").unwrap();
        verify_marker(&mut file).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"x").unwrap();
        assert!(verify_marker(&mut file).is_err());
    }
    #[test]
    fn eof_is_success_only_with_positive_acknowledgment() {
        for stream in [Stream::Stdout, Stream::Stderr] {
            assert!(capture_failure_phase(stream, Ok(true)).is_none());
            assert!(capture_failure_phase(stream, Ok(false)).is_some());
            assert!(capture_failure_phase(stream, Err(mpsc::RecvTimeoutError::Timeout)).is_some());
            assert!(
                capture_failure_phase(stream, Err(mpsc::RecvTimeoutError::Disconnected)).is_some()
            );
        }
    }
}

#[cfg(test)]
mod stop_witness_tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn accepted_missing_group_is_not_a_stop_dispatch() {
        use std::os::unix::process::ExitStatusExt;
        let killed = std::process::ExitStatus::from_raw(libc::SIGKILL);
        assert_eq!(
            stop_witness((true, None), Some(killed), false),
            StopWitness::Ambiguous
        );
        assert_eq!(
            stop_witness((true, None), Some(killed), true),
            StopWitness::Stopped
        );
    }
    #[cfg(windows)]
    #[test]
    fn observed_exit_one_differs_from_owned_job_dispatch() {
        use std::os::windows::process::ExitStatusExt;
        let code_one = std::process::ExitStatus::from_raw(1);
        let marker = std::process::ExitStatus::from_raw(lasso_process::WINDOWS_STOP_EXIT_CODE);
        assert_eq!(
            stop_witness((false, Some(1)), Some(code_one), true),
            StopWitness::Crashed
        );
        assert_eq!(
            stop_witness((true, None), Some(code_one), true),
            StopWitness::Crashed
        );
        assert_eq!(
            stop_witness((true, None), Some(marker), true),
            StopWitness::Stopped
        );
        assert_eq!(
            stop_witness((true, None), Some(marker), false),
            StopWitness::Ambiguous
        );
    }
}
