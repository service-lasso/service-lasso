#![cfg(target_os = "macos")]
// Include the real group owner; the new backend and Darwin clearance stay dormant.
#[allow(dead_code)]
mod custody {
    include!("../src/custody.rs");
    pub mod darwin {
        include!("../src/pty_darwin.rs");
    }
}
use custody::darwin::{
    dead_original_alone_for_qualification, elapsed_clock,
    foreign_original_refused_for_qualification, mismatched_identity_refused_for_qualification, Pty,
};
use lasso_process::LaunchSpec;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn generated() -> PathBuf {
    let path = tempfile::Builder::new()
        .prefix("darwin2609-")
        .tempdir()
        .unwrap()
        .keep();
    let path = path.canonicalize().unwrap();
    std::fs::write(
        path.join("generated-terminal"),
        b"darwin2609-private-fixture\n",
    )
    .unwrap();
    path
}
fn spec(root: &Path, tree: bool) -> LaunchSpec {
    LaunchSpec {
        program: std::env::current_exe().unwrap().canonicalize().unwrap(),
        lease_path: None,
        args: vec![
            "--exact".into(),
            "child_terminal".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ],
        cwd: root.into(),
        env: BTreeMap::from([
            ("PATH".into(), "".into()),
            ("HOME".into(), root.display().to_string()),
            ("D2609_ROOT".into(), root.display().to_string()),
            ("D2609_ROLE".into(), "terminal".into()),
            ("D2609_TREE".into(), if tree { "1" } else { "0" }.into()),
        ]),
        ports: vec![],
        health: None,
        log_capacity: 65536,
        startup_timeout_ms: 5000,
    }
}
fn wait_text(pty: &Pty, bytes: &mut Vec<u8>, expected: &[u8]) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let (next, dropped, _) = pty.read().unwrap();
        assert_eq!(dropped, 0);
        bytes.extend(next);
        assert!(bytes.len() <= 262144);
        if bytes.windows(expected.len()).any(|w| w == expected) {
            return;
        }
        assert!(Instant::now() < until, "Darwin private marker deadline");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn leaf_id(text: &str) -> Option<u32> {
    let tail = text.split_once("leaf=")?.1.lines().next()?.trim();
    if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    tail.parse::<u32>().ok().filter(|&pid| pid > 0)
}
#[test]
fn owned_leaf_marker_allows_harness_prefix_but_not_malformed_pid() {
    for text in [
        "leaf=123\r\n",
        "test child_terminal ... leaf=123\r\nnative-size=24x80\r\n",
    ] {
        assert_eq!(leaf_id(text), Some(123));
    }
    for text in [
        "native-size=24x80",
        "leaf=",
        "leaf=0\n",
        "leaf=123foreign\n",
    ] {
        assert_eq!(leaf_id(text), None);
    }
}
fn info(pid: u32) -> libc::proc_bsdinfo {
    let mut value: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&value) as i32;
    assert_eq!(
        unsafe {
            libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDTBSDINFO,
                0,
                (&mut value as *mut libc::proc_bsdinfo).cast(),
                size,
            )
        },
        size
    );
    assert_eq!(value.pbi_pid, pid);
    assert_eq!(value.pbi_uid, unsafe { libc::geteuid() });
    value
}
struct Witness {
    queue: File,
    pid: u32,
}
impl Witness {
    fn hold(pid: u32, parent: u32, group: u32) -> Self {
        let before = info(pid);
        assert_eq!(before.pbi_ppid, parent);
        assert_eq!(before.pbi_pgid, group);
        let mut path = [0u8; 4096];
        let n =
            unsafe { libc::proc_pidpath(pid as i32, path.as_mut_ptr().cast(), path.len() as u32) };
        assert!(n > 0);
        let nul = path.iter().position(|b| *b == 0).unwrap();
        assert_eq!(
            Path::new(std::str::from_utf8(&path[..nul]).unwrap())
                .canonicalize()
                .unwrap(),
            std::env::current_exe().unwrap().canonicalize().unwrap()
        );
        let descriptor = unsafe { libc::kqueue() };
        assert!(descriptor >= 0);
        let queue = unsafe { File::from_raw_fd(descriptor) };
        assert_eq!(
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) },
            0
        );
        let event = libc::kevent {
            ident: pid as libc::uintptr_t,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        assert_eq!(
            unsafe {
                libc::kevent(
                    queue.as_raw_fd(),
                    &event,
                    1,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null(),
                )
            },
            0
        );
        let after = info(pid);
        assert_eq!(
            (
                before.pbi_ppid,
                before.pbi_pgid,
                before.pbi_start_tvsec,
                before.pbi_start_tvusec
            ),
            (
                after.pbi_ppid,
                after.pbi_pgid,
                after.pbi_start_tvsec,
                after.pbi_start_tvusec
            )
        );
        Self { queue, pid }
    }
    fn alive(&self) {
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        let timeout = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    &mut event,
                    1,
                    &timeout,
                )
            },
            0,
            "original process exited before control boundary"
        );
    }
    fn exited(self) {
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        let timeout = libc::timespec {
            tv_sec: 5,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    &mut event,
                    1,
                    &timeout,
                )
            },
            1
        );
        let (ident, filter) = (event.ident, event.filter);
        assert_eq!(ident, self.pid as libc::uintptr_t);
        assert_eq!(filter, libc::EVFILT_PROC);
        assert_eq!(event.flags & libc::EV_ERROR, 0);
        assert_ne!(event.fflags & libc::NOTE_EXIT, 0);
    }
}
#[test]
fn child_terminal() {
    if std::env::var("D2609_ROLE").as_deref() != Ok("terminal") {
        return;
    }
    let root = PathBuf::from(std::env::var_os("D2609_ROOT").unwrap());
    assert_eq!(
        std::fs::read(root.join("generated-terminal")).unwrap(),
        b"darwin2609-private-fixture\n"
    );
    use std::io::IsTerminal;
    assert!(
        std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal()
            && std::io::stderr().is_terminal()
    );
    assert_eq!(unsafe { libc::tcgetpgrp(0) }, std::process::id() as i32);
    match std::env::var("D2609_MODE").as_deref() {
        Ok("immediate") => {
            std::io::stdout().write_all(&vec![b'Q'; 32768]).unwrap();
            println!("darwin-immediate-tail");
            std::io::stdout().flush().unwrap();
            return;
        }
        Ok("blocked") => {
            let mut settings: libc::termios = unsafe { std::mem::zeroed() };
            assert_eq!(unsafe { libc::tcgetattr(0, &mut settings) }, 0);
            unsafe {
                libc::cfmakeraw(&mut settings);
            }
            assert_eq!(unsafe { libc::tcsetattr(0, libc::TCSANOW, &settings) }, 0);
            println!("raw-ready");
            std::io::stdout().flush().unwrap();
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        _ => {}
    }
    if std::env::var("D2609_TREE").as_deref() == Ok("1") {
        let mut leaf = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_leaf", "--nocapture", "--test-threads=1"])
            .env("D2609_ROLE", "leaf")
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        println!("leaf={}", leaf.id());
        // The existing Tree, not this fixture, owns group teardown.
        std::thread::spawn(move || {
            let _ = leaf.wait();
        });
    }
    loop {
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        assert_eq!(unsafe { libc::ioctl(0, libc::TIOCGWINSZ, &mut size) }, 0);
        println!("native-size={}x{}", size.ws_row, size.ws_col);
        std::io::stdout().flush().unwrap();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).unwrap() == 0 {
            return;
        }
        if line == "finish\n" {
            println!("darwin-final-tail");
            return;
        }
        println!("accepted={}", line.trim_end());
    }
}
#[test]
fn child_leaf() {
    if std::env::var("D2609_ROLE").as_deref() != Ok("leaf") {
        return;
    }
    // Session-leader exit otherwise sends SIGHUP to this foreground group.
    // This generated negative control must remain alive for Tree's SIGKILL.
    assert_ne!(
        unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) },
        libc::SIG_ERR
    );
    println!("darwin-leaf-running={}", std::process::id());
    std::io::stdout().flush().unwrap();
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}
#[test]
fn actual_darwin_io_resize_eof_and_joined_capture() {
    let root = generated();
    let spec = spec(&root, false);
    assert!(Pty::spawn(&spec, 0, 80).is_err());
    let (mut tree, mut pty) = Pty::spawn(&spec, 24, 80).unwrap();
    let leader = Witness::hold(tree.child().id(), std::process::id(), tree.child().id());
    let mut bytes = vec![];
    wait_text(&pty, &mut bytes, b"native-size=24x80");
    assert!(!dead_original_alone_for_qualification(&tree));
    assert!(pty.input(&[]).is_err());
    assert!(pty.input(&vec![b'x'; 4097]).is_err());
    assert!(pty.input_v2(&vec![b'x'; 48001]).is_err());
    pty.resize(31, 99).unwrap();
    pty.input_v2(b"darwin-witness\n").unwrap();
    wait_text(&pty, &mut bytes, b"accepted=darwin-witness");
    wait_text(&pty, &mut bytes, b"native-size=31x99");
    pty.input(b"finish\n").unwrap();
    wait_text(&pty, &mut bytes, b"darwin-final-tail");
    pty.finish_capture(Duration::from_secs(5)).unwrap();
    assert!(pty.read().unwrap().2);
    leader.exited();
    assert!(dead_original_alone_for_qualification(&tree));
    assert!(mismatched_identity_refused_for_qualification(&tree));
    tree.stop().unwrap();
    tree.stop().unwrap();
    drop(pty);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn exited_leader_stream_eof_does_not_release_a_live_original_group() {
    let root = generated();
    let (mut tree, mut pty) = Pty::spawn(&spec(&root, true), 24, 80).unwrap();
    let pid = tree.child().id();
    let leader = Witness::hold(pid, std::process::id(), pid);
    let mut bytes = vec![];
    wait_text(&pty, &mut bytes, b"native-size=24x80");
    let text = std::str::from_utf8(&bytes).unwrap();
    let leaf = leaf_id(text).expect("owned leaf marker missing");
    wait_text(
        &pty,
        &mut bytes,
        format!("darwin-leaf-running={leaf}").as_bytes(),
    );
    let descendant = Witness::hold(leaf, pid, pid);
    assert!(!dead_original_alone_for_qualification(&tree));
    pty.input(b"finish\n").unwrap();
    wait_text(&pty, &mut bytes, b"darwin-final-tail");
    leader.exited();
    descendant.alive();
    assert!(!dead_original_alone_for_qualification(&tree));
    // XNU revokes the controlling terminal on session-leader exit. Genuine
    // stream EOF must never stand in for the independent Tree custody proof.
    pty.finish_capture(Duration::from_secs(5)).unwrap();
    descendant.alive();
    assert!(!dead_original_alone_for_qualification(&tree));
    tree.stop().unwrap();
    descendant.exited();
    pty.finish_capture(Duration::from_secs(5)).unwrap();
    drop(pty);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn child_clock() {
    if std::env::var("D2609_ROLE").as_deref() != Ok("clock") {
        return;
    }
    let before = elapsed_clock().unwrap();
    assert_eq!(unsafe { libc::raise(libc::SIGSTOP) }, 0);
    assert!(elapsed_clock().unwrap().checked_sub(before).unwrap() >= Duration::from_millis(350));
}
#[test]
fn continuous_clock_passes_real_process_suspend_without_wall_clock() {
    let root = generated();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_clock", "--nocapture", "--test-threads=1"])
        .env_clear()
        .env("PATH", "")
        .env("HOME", &root)
        .env("D2609_ROLE", "clock")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    struct StopGuard(std::process::Child);
    impl Drop for StopGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut child = StopGuard(child);
    let mut status = 0;
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let observed = unsafe {
            libc::waitpid(
                child.0.id() as i32,
                &mut status,
                libc::WUNTRACED | libc::WNOHANG,
            )
        };
        assert!(observed >= 0);
        if observed != 0 {
            assert!(libc::WIFSTOPPED(status));
            break;
        }
        assert!(Instant::now() < until, "clock child did not stop");
        std::thread::sleep(Duration::from_millis(5));
    }
    let before = elapsed_clock().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(elapsed_clock().unwrap().checked_sub(before).unwrap() >= Duration::from_millis(350));
    assert_eq!(unsafe { libc::kill(child.0.id() as i32, libc::SIGCONT) }, 0);
    assert!(child.0.wait().unwrap().success());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn immediate_slave_close_preserves_all_final_readable_bytes_before_eof() {
    let root = generated();
    let mut launch = spec(&root, false);
    launch.env.insert("D2609_MODE".into(), "immediate".into());
    let (mut tree, mut pty) = Pty::spawn(&launch, 24, 80).unwrap();
    pty.finish_capture(Duration::from_secs(5)).unwrap();
    let (bytes, dropped, eof) = pty.read().unwrap();
    assert!(eof);
    assert_eq!(dropped, 0);
    assert!(bytes.windows(32768).any(|s| s.iter().all(|b| *b == b'Q')));
    assert_eq!(
        bytes
            .windows(b"darwin-immediate-tail".len())
            .filter(|s| *s == b"darwin-immediate-tail")
            .count(),
        1
    );
    tree.stop().unwrap();
    drop(pty);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn actual_late_reader_close_is_failed_and_never_clean_eof() {
    let root = generated();
    let (mut tree, mut pty) = Pty::spawn(&spec(&root, false), 24, 80).unwrap();
    let pid = tree.child().id();
    let original = Witness::hold(pid, std::process::id(), pid);
    let mut bytes = vec![];
    wait_text(&pty, &mut bytes, b"native-size=24x80");
    pty.fail_reader_for_qualification();
    let until = Instant::now() + Duration::from_secs(3);
    while pty.read().is_ok() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(pty.reader_failure_confirmed());
    assert!(pty.finish_capture(Duration::from_secs(1)).is_err());
    tree.stop().unwrap();
    original.exited();
    assert!(pty.read().is_err());
    drop(pty);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn actual_backpressure_quarantines_input_after_one_native_uncertain_write() {
    let root = generated();
    let mut launch = spec(&root, false);
    launch.env.insert("D2609_MODE".into(), "blocked".into());
    let (mut tree, mut pty) = Pty::spawn(&launch, 24, 80).unwrap();
    let pid = tree.child().id();
    let original = Witness::hold(pid, std::process::id(), pid);
    let mut bytes = vec![];
    wait_text(&pty, &mut bytes, b"raw-ready");
    let mut uncertain = false;
    for round in 0..64u8 {
        let part = vec![b'A' + round % 26; 48000];
        if let Err(error) = pty.input_v2(&part) {
            assert!(
                error.to_string() == "incomplete Darwin terminal write"
                    || matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    )
            );
            uncertain = true;
            break;
        }
    }
    assert!(uncertain, "raw slave did not establish native backpressure");
    assert_eq!(
        pty.input_v2(b"must-not-retry").unwrap_err().to_string(),
        "Darwin input refused"
    );
    tree.stop().unwrap();
    original.exited();
    pty.finish_capture(Duration::from_secs(5)).unwrap();
    drop(pty);
    std::fs::remove_dir_all(root).unwrap();
}

unsafe extern "C" fn helper_interrupt_input(_: libc::c_int) {
    // Qualification helper only. close is async-signal-safe; the original Tree
    // stays live until the helper returns/unwinds through its owned scope.
    unsafe {
        libc::close(0);
    }
}
#[test]
fn child_host() {
    if std::env::var("D2609_ROLE").as_deref() != Ok("host") {
        return;
    }
    let root = PathBuf::from(std::env::var_os("D2609_ROOT").unwrap());
    assert_eq!(
        std::fs::read(root.join("generated-terminal")).unwrap(),
        b"darwin2609-private-fixture\n"
    );
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = helper_interrupt_input as *const () as usize;
    assert_eq!(unsafe { libc::sigemptyset(&mut action.sa_mask) }, 0);
    assert_eq!(
        unsafe { libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut()) },
        0
    );
    struct ExpectedUnwind {
        root: PathBuf,
        expected: bool,
    }
    impl Drop for ExpectedUnwind {
        fn drop(&mut self) {
            if self.expected && std::thread::panicking() {
                use std::os::unix::fs::OpenOptionsExt;
                let mut marker = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(self.root.join("expected-owner-unwind"))
                    .unwrap();
                marker
                    .write_all(b"darwin2609-expected-owner-unwind\n")
                    .unwrap();
                marker.sync_all().unwrap();
            }
        }
    }
    // Declared before Tree: witness is written only after its unwind cleanup.
    let mut expected_unwind = ExpectedUnwind {
        root: root.clone(),
        expected: false,
    };
    let (mut tree, mut pty) = Pty::spawn(&spec(&root, true), 24, 80).unwrap();
    let mut bytes = vec![];
    wait_text(&pty, &mut bytes, b"native-size=24x80");
    let text = std::str::from_utf8(&bytes).unwrap();
    let leaf = leaf_id(text).expect("owned leaf marker missing");
    wait_text(
        &pty,
        &mut bytes,
        format!("darwin-leaf-running={leaf}").as_bytes(),
    );
    println!("owner-ready={},{}", tree.child().id(), leaf);
    std::io::stdout().flush().unwrap();
    let mut signal = [0];
    match std::io::stdin().read(&mut signal) {
        Ok(0) => {}
        Ok(1) if signal[0] == b'u' => {
            expected_unwind.expected = true;
            panic!("controlled owner unwind");
        }
        Ok(_) => panic!("unexpected owner control byte"),
        Err(_) => panic!("owner control read unconfirmed"),
    }
    tree.stop().unwrap();
    pty.finish_capture(Duration::from_secs(5)).unwrap();
}
struct HelperOwner(std::process::Child);
impl HelperOwner {
    fn wait(&mut self) -> std::process::ExitStatus {
        self.0.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "original helper did not drain");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for HelperOwner {
    fn drop(&mut self) {
        self.0.stdin.take();
        // No numerical signal after Child has reaped the original process.
        if matches!(self.0.try_wait(), Ok(None)) {
            unsafe {
                libc::kill(self.0.id() as i32, libc::SIGTERM);
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            while matches!(self.0.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            eprintln!("Original Darwin helper cleanup unconfirmed; retain generated fixture");
        }
    }
}
#[test]
fn original_owner_pipe_eof_and_unwind_drain_observed_session_and_leaf() {
    use std::os::unix::process::CommandExt;
    for case in ["eof", "unwind", "unrelated"] {
        let root = generated();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_host", "--nocapture", "--test-threads=1"])
            .env_clear()
            .env("PATH", "")
            .env("HOME", &root)
            .env("D2609_ROOT", &root)
            .env("D2609_ROLE", "host")
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut owner = HelperOwner(child);
        let pid = owner.0.id();
        let host = Witness::hold(pid, std::process::id(), pid);
        let output = owner.0.stdout.take().unwrap();
        let fd = output.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
            0
        );
        let mut output = BufReader::new(output);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut text = String::new();
        let ids = loop {
            match output.read_line(&mut text) {
                Ok(0) => panic!("owner ended before readiness"),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("owned readiness failed: {e}"),
            }
            assert!(text.len() < 8192);
            if let Some(line) = text
                .split("owner-ready=")
                .nth(1)
                .and_then(|s| s.split_once('\n').map(|(line, _)| line))
            {
                if let Some((a, b)) = line.trim().split_once(',') {
                    if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                        break (a, b);
                    }
                }
            }
            assert!(Instant::now() < deadline, "owner readiness deadline");
            std::thread::sleep(Duration::from_millis(5));
        };
        let leader = Witness::hold(ids.0, pid, ids.0);
        let leaf = Witness::hold(ids.1, ids.0, ids.0);
        host.alive();
        leader.alive();
        leaf.alive();
        if case != "eof" {
            owner
                .0
                .stdin
                .as_mut()
                .unwrap()
                .write_all(if case == "unwind" { b"u" } else { b"!" })
                .unwrap();
        }
        let status = owner.wait();
        assert_eq!(status.success(), case == "eof");
        let witness = root.join("expected-owner-unwind");
        if case == "unwind" {
            assert_eq!(
                std::fs::read(witness).unwrap(),
                b"darwin2609-expected-owner-unwind\n"
            );
        } else {
            assert!(!witness.exists());
        }
        host.exited();
        leader.exited();
        leaf.exited();
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn child_failed_spawn() {
    if std::env::var("D2609_ROLE").as_deref() != Ok("failed-spawn") {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let root = PathBuf::from(std::env::var_os("D2609_ROOT").unwrap());
    assert_eq!(
        std::fs::read(root.join("generated-terminal")).unwrap(),
        b"darwin2609-private-fixture\n"
    );
    let program = root.join("not-executable");
    std::fs::write(&program, b"generated non executable fixture\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut launch = spec(&root, false);
    launch.program = program;
    launch.validate().unwrap();
    let descriptors = || std::fs::read_dir("/dev/fd").unwrap().count();
    let before = descriptors();
    for _ in 0..32 {
        let error = match Pty::spawn(&launch, 24, 80) {
            Err(error) => error,
            Ok(_) => panic!("non executable program launched"),
        };
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            descriptors(),
            before,
            "failed spawn leaked original PTY descriptors"
        );
    }
    use std::os::unix::fs::OpenOptionsExt;
    let mut completion = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(root.join("failed-exec-complete"))
        .unwrap();
    completion
        .write_all(b"darwin2609-failed-exec-32\n")
        .unwrap();
    completion.sync_all().unwrap();
}
#[test]
fn actual_failed_exec_releases_all_original_pty_descriptors() {
    let root = generated();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_failed_spawn",
            "--nocapture",
            "--test-threads=1",
        ])
        .env_clear()
        .env("PATH", "")
        .env("HOME", &root)
        .env("D2609_ROOT", &root)
        .env("D2609_ROLE", "failed-spawn")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "owned failed-spawn descriptor control failed"
    );
    assert_eq!(
        std::fs::read(root.join("failed-exec-complete")).unwrap(),
        b"darwin2609-failed-exec-32\n"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn empty_child_selection_or_unadmitted_role_cannot_publish_failed_exec_completion() {
    for (selection, role) in [
        ("does_not_exist2609", "failed-spawn"),
        ("child_failed_spawn", "not-admitted"),
    ] {
        let root = generated();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", selection, "--nocapture", "--test-threads=1"])
            .env_clear()
            .env("PATH", "")
            .env("HOME", &root)
            .env("D2609_ROOT", &root)
            .env("D2609_ROLE", role)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(!root.join("failed-exec-complete").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn dead_original_clearance_never_uses_another_owned_session() {
    let first_root = generated();
    let second_root = generated();
    let (mut first, mut first_pty) = Pty::spawn(&spec(&first_root, false), 24, 80).unwrap();
    let (mut second, mut second_pty) = Pty::spawn(&spec(&second_root, false), 24, 80).unwrap();
    let first_pid = first.child().id();
    let second_pid = second.child().id();
    let first_witness = Witness::hold(first_pid, std::process::id(), first_pid);
    let second_witness = Witness::hold(second_pid, std::process::id(), second_pid);
    let (mut first_bytes, mut second_bytes) = (vec![], vec![]);
    wait_text(&first_pty, &mut first_bytes, b"native-size=24x80");
    wait_text(&second_pty, &mut second_bytes, b"native-size=24x80");
    assert!(!dead_original_alone_for_qualification(&first));
    assert!(!dead_original_alone_for_qualification(&second));
    first_pty.input(b"finish\n").unwrap();
    second_pty.input(b"finish\n").unwrap();
    wait_text(&first_pty, &mut first_bytes, b"darwin-final-tail");
    wait_text(&second_pty, &mut second_bytes, b"darwin-final-tail");
    first_pty.finish_capture(Duration::from_secs(5)).unwrap();
    second_pty.finish_capture(Duration::from_secs(5)).unwrap();
    first_witness.exited();
    second_witness.exited();
    assert!(dead_original_alone_for_qualification(&first));
    assert!(dead_original_alone_for_qualification(&second));
    assert!(foreign_original_refused_for_qualification(&first, &second));
    assert!(foreign_original_refused_for_qualification(&second, &first));
    assert!(mismatched_identity_refused_for_qualification(&first));
    assert!(mismatched_identity_refused_for_qualification(&second));
    first.stop().unwrap();
    second.stop().unwrap();
    first.stop().unwrap();
    second.stop().unwrap();
    drop(first_pty);
    drop(second_pty);
    std::fs::remove_dir_all(first_root).unwrap();
    std::fs::remove_dir_all(second_root).unwrap();
}
