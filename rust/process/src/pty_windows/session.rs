//! Private console shutdown ownership; no public transport or source admission.
use super::{Delivery, InputWriter, NativeProcess, Pipe, PseudoConsole};
use std::{
    collections::VecDeque,
    io::{self, Read},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

static BUSY: AtomicBool = AtomicBool::new(false);
static RETAINED: Mutex<Vec<Resources>> = Mutex::new(Vec::new());
struct Permit;
impl Permit {
    fn acquire() -> io::Result<Self> {
        BUSY.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| io::Error::other("terminal console busy or unsettled"))?;
        Ok(Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

struct Buffer {
    bytes: VecDeque<u8>,
    dropped: u64,
    eof: bool,
    capacity: usize,
}
struct Resources {
    child: Option<NativeProcess>,
    console: Arc<Mutex<Option<PseudoConsole>>>,
    writer: Option<InputWriter>,
    reader: Option<JoinHandle<()>>,
    closer: Option<JoinHandle<()>>,
    capture: Arc<Mutex<Buffer>>,
    failed: Arc<AtomicBool>,
    close_returned: Arc<AtomicBool>,
    had_console: bool,
    closing: bool,
    _permit: Permit,
}

/// Private bytes deliberately implement neither Debug nor Serialize.
pub(super) struct Output {
    pub(super) bytes: Vec<u8>,
    pub(super) dropped: u64,
    pub(super) eof: bool,
}
impl Drop for Output {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}

pub(super) struct Session(Option<Resources>);
impl Session {
    pub(super) fn spawn(
        spec: &lasso_process::LaunchSpec,
        rows: u16,
        columns: u16,
    ) -> io::Result<Self> {
        spec.validate()?;
        super::geometry(rows, columns)?;
        if spec.health.is_some() || !spec.ports.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "unsupported terminal health policy",
            ));
        }
        let permit = Permit::acquire()?;
        let input = Pipe::create()?;
        let output = Pipe::create()?;
        let capture = Arc::new(Mutex::new(Buffer {
            bytes: VecDeque::new(),
            dropped: 0,
            eof: false,
            capacity: spec.log_capacity,
        }));
        let failed = Arc::new(AtomicBool::new(false));
        let sink = Arc::clone(&capture);
        let reader_failed = Arc::clone(&failed);
        let mut read = output.read.try_clone()?;
        let reader = thread::Builder::new()
            .name("terminal-output".into())
            .spawn(move || {
                let mut bytes = [0; 4096];
                loop {
                    let count = match read.read(&mut bytes) {
                        Ok(0) => 0,
                        Ok(count) => count,
                        // ReadFile's broken pipe means every original writer closed.
                        Err(error) if error.raw_os_error() == Some(109) => 0,
                        Err(_) => {
                            reader_failed.store(true, Ordering::Release);
                            return;
                        }
                    };
                    let Ok(mut sink) = sink.lock() else {
                        reader_failed.store(true, Ordering::Release);
                        return;
                    };
                    if count == 0 {
                        sink.eof = true;
                        return;
                    }
                    for &byte in &bytes[..count] {
                        if sink.bytes.len() == sink.capacity {
                            sink.bytes.pop_front();
                            let Some(dropped) = sink.dropped.checked_add(1) else {
                                reader_failed.store(true, Ordering::Release);
                                return;
                            };
                            sink.dropped = dropped;
                        }
                        sink.bytes.push_back(byte);
                    }
                }
            })?;
        let mut session = Self(Some(Resources {
            child: None,
            console: Arc::new(Mutex::new(None)),
            writer: None,
            reader: Some(reader),
            closer: None,
            capture,
            failed,
            close_returned: Arc::new(AtomicBool::new(false)),
            had_console: false,
            closing: false,
            _permit: permit,
        }));
        // Output is already draining before creation can write VT. On refusal,
        // close the original child endpoints before trying to join the reader.
        let console = match PseudoConsole::create(&input, &output, rows, columns) {
            Ok(console) => console,
            Err(error) => {
                drop(input);
                drop(output);
                return Err(error);
            }
        };
        let resources = session.0.as_mut().unwrap();
        resources.console = Arc::new(Mutex::new(Some(console)));
        resources.had_console = true;
        let Pipe { read, write } = input;
        drop(read);
        drop(output);
        resources.writer = Some(InputWriter::new(write));
        let child = {
            let console = resources
                .console
                .lock()
                .map_err(|_| io::Error::other("terminal console poisoned"))?;
            NativeProcess::spawn(spec, console.as_ref().unwrap())?
        };
        resources.child = Some(child);
        Ok(session)
    }

    fn available(&mut self) -> io::Result<&mut Resources> {
        let resources = self.0.as_mut().unwrap();
        if resources.closing
            || resources.failed.load(Ordering::Acquire)
            || resources
                .capture
                .lock()
                .map_err(|_| io::Error::other("terminal output poisoned"))?
                .eof
            || !resources
                .child
                .as_ref()
                .ok_or_else(|| io::Error::other("terminal process unavailable"))?
                .running()?
        {
            return Err(io::Error::other("terminal session unavailable"));
        }
        Ok(resources)
    }

    pub(super) fn input(&mut self, bytes: Vec<u8>) -> io::Result<Delivery> {
        self.available()?.writer.as_mut().unwrap().input(bytes)
    }

    pub(super) fn resize(&mut self, rows: u16, columns: u16) -> io::Result<()> {
        let resources = self.available()?;
        let console = resources
            .console
            .lock()
            .map_err(|_| io::Error::other("terminal console poisoned"))?;
        console
            .as_ref()
            .ok_or_else(|| io::Error::other("terminal console unavailable"))?
            .resize(rows, columns)
    }

    pub(super) fn output(&self) -> io::Result<Output> {
        let resources = self.0.as_ref().unwrap();
        if resources.failed.load(Ordering::Acquire) {
            return Err(io::Error::other("terminal capture failed"));
        }
        let buffer = resources
            .capture
            .lock()
            .map_err(|_| io::Error::other("terminal output poisoned"))?;
        Ok(Output {
            bytes: buffer.bytes.iter().copied().collect(),
            dropped: buffer.dropped,
            eof: buffer.eof,
        })
    }

    pub(super) fn finish(&mut self) -> io::Result<Output> {
        self.0.as_mut().unwrap().shutdown()?;
        self.output()
    }

    pub(super) fn retry_retained() -> io::Result<()> {
        let mut retained = RETAINED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(resources) = retained.first_mut() {
            resources.shutdown()?;
        }
        retained.clear();
        Ok(())
    }
}

impl Resources {
    fn shutdown(&mut self) -> io::Result<()> {
        self.closing = true;
        let stopped = self
            .child
            .as_mut()
            .map_or(Ok(()), NativeProcess::stop)
            .is_ok();
        let quarantined_stopped = NativeProcess::retry_quarantined().is_ok();
        if self.had_console && !self.close_returned.load(Ordering::Acquire) && self.closer.is_none()
        {
            let console = Arc::clone(&self.console);
            let returned = Arc::clone(&self.close_returned);
            // The original console stays in the shared owner if thread creation
            // fails; no handle is lost in a failed spawn's discarded closure.
            self.closer = Some(thread::Builder::new().name("terminal-close".into()).spawn(
                move || {
                    let Ok(mut owned) = console.lock() else {
                        return;
                    };
                    if let Some(console) = owned.take() {
                        drop(owned);
                        console.close();
                        returned.store(true, Ordering::Release);
                    }
                },
            )?);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let writer_done = self
                .writer
                .as_mut()
                .is_none_or(InputWriter::writer_finished);
            if self.reader.as_ref().is_some_and(JoinHandle::is_finished)
                && self.reader.take().unwrap().join().is_err()
            {
                self.failed.store(true, Ordering::Release);
            }
            if self.closer.as_ref().is_some_and(JoinHandle::is_finished)
                && self.closer.take().unwrap().join().is_err()
            {
                self.failed.store(true, Ordering::Release);
            }
            let eof = self
                .capture
                .lock()
                .map_err(|_| io::Error::other("terminal output poisoned"))?
                .eof;
            if stopped
                && quarantined_stopped
                && writer_done
                && self.reader.is_none()
                && self.closer.is_none()
                && eof
                && (!self.had_console || self.close_returned.load(Ordering::Acquire))
                && !self.failed.load(Ordering::Acquire)
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other("terminal shutdown unsettled"));
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(mut resources) = self.0.take() {
            if resources.shutdown().is_err() {
                // At most one roster exists: its Permit remains held. Threads,
                // input, original process and console ownership all stay live.
                RETAINED
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(resources);
            }
        }
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use std::{
        collections::BTreeMap,
        io::Write,
        net::{TcpListener, TcpStream},
        os::windows::io::AsRawHandle,
        path::PathBuf,
        process::Command,
    };

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        size: super::super::Coord,
        cursor: super::super::Coord,
        attributes: u16,
        window: Rect,
        maximum: super::super::Coord,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleScreenBufferInfo(output: super::super::Handle, info: *mut Info) -> i32;
        fn GetConsoleMode(input: super::super::Handle, mode: *mut u32) -> i32;
    }
    fn observed_geometry() -> String {
        let mut mode = 0;
        assert_ne!(
            unsafe { GetConsoleMode(std::io::stdin().as_raw_handle(), &mut mode) },
            0
        );
        let mut info = Info::default();
        assert_ne!(
            unsafe { GetConsoleScreenBufferInfo(std::io::stdout().as_raw_handle(), &mut info) },
            0
        );
        format!(
            "{}x{}",
            info.window.bottom - info.window.top + 1,
            info.window.right - info.window.left + 1
        )
    }

    // Invoked only as an original child of the generated ConPTY owner below.
    #[test]
    #[ignore = "private native child fixture, launched by its held original owner"]
    #[allow(clippy::zombie_processes)] // Original Job owns and drains this descendant.
    fn console_child() {
        assert_eq!(observed_geometry(), "24x80");
        std::fs::write("initial-geometry", observed_geometry()).unwrap();
        let _descendant = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "custody::pty_windows::session::host_tests::console_leaf",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .spawn()
            .unwrap();
        print!("\r\nnative-conpty-witness\r\n");
        std::io::stdout().flush().unwrap();
        let mut input = String::new();
        assert_ne!(std::io::stdin().read_line(&mut input).unwrap(), 0);
        let input = input.trim_end_matches(['\r', '\n']);
        std::fs::write("observed-input", input.as_bytes()).unwrap();
        let mut count = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open("input-count")
            .unwrap();
        count.write_all(b"1").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let geometry = loop {
            let value = observed_geometry();
            if value == "36x120" {
                break value;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        };
        std::fs::write("resized-geometry", geometry).unwrap();
        println!("native-input-observed");
        std::io::stdout().flush().unwrap();
        loop {
            thread::sleep(Duration::from_secs(1));
        }
    }

    #[test]
    #[ignore = "private original descendant fixture, never selected as a service"]
    fn console_leaf() {
        let address = std::env::var("CONPTY_FIXTURE_ADDRESS").unwrap();
        let listener = TcpListener::bind(address).unwrap();
        for mut stream in listener.incoming().flatten() {
            let _ = stream.write_all(b"owned-conpty-leaf\n");
        }
    }

    struct Root {
        path: PathBuf,
        accepted: bool,
    }
    impl Drop for Root {
        fn drop(&mut self) {
            if self.accepted {
                let _ = std::fs::remove_dir_all(&self.path);
            }
            // Failed roots and native observations remain for diagnosis.
        }
    }
    fn wait_for(mut observed: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !observed() {
            assert!(Instant::now() < deadline, "native observation deadline");
            thread::sleep(Duration::from_millis(5));
        }
    }
    fn spec(root: &Root, address: std::net::SocketAddr) -> lasso_process::LaunchSpec {
        lasso_process::LaunchSpec {
            program: std::env::current_exe().unwrap(),
            lease_path: None,
            args: vec![
                "--exact".into(),
                "custody::pty_windows::session::host_tests::console_child".into(),
                "--ignored".into(),
                "--nocapture".into(),
                "--test-threads=1".into(),
            ],
            cwd: root.path.clone(),
            env: BTreeMap::from([
                ("SystemRoot".into(), std::env::var("SystemRoot").unwrap()),
                ("CONPTY_FIXTURE_ADDRESS".into(), address.to_string()),
            ]),
            ports: Vec::new(),
            health: None,
            log_capacity: 65536,
            startup_timeout_ms: 1500,
        }
    }

    #[test]
    fn actual_conpty_io_resize_eof_and_drop_drain_original_job_descendants() -> io::Result<()> {
        let _fixture = super::super::FIXTURE_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for explicit_finish in [true, false] {
            let mut root = Root {
                path: tempfile::tempdir()?.keep().canonicalize()?,
                accepted: false,
            };
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let address = listener.local_addr()?;
            drop(listener);
            let mut session = Session::spawn(&spec(&root, address), 24, 80)?;
            wait_for(|| {
                std::fs::read(root.path.join("initial-geometry"))
                    .is_ok_and(|value| value == b"24x80")
                    && TcpStream::connect_timeout(&address, Duration::from_millis(20)).is_ok()
            });
            assert_eq!(std::fs::read(root.path.join("initial-geometry"))?, b"24x80");
            wait_for(|| {
                session.output().is_ok_and(|out| {
                    out.bytes
                        .windows(b"native-conpty-witness".len())
                        .any(|part| part == b"native-conpty-witness")
                })
            });
            assert!(!session.output()?.eof);
            session.resize(36, 120)?;
            assert!(matches!(
                session.input(b"owned-input\r".to_vec())?,
                Delivery::Complete
            ));
            wait_for(|| {
                std::fs::read(root.path.join("resized-geometry"))
                    .is_ok_and(|value| value == b"36x120")
            });
            assert_eq!(
                std::fs::read(root.path.join("observed-input"))?,
                b"owned-input"
            );
            assert_eq!(std::fs::read(root.path.join("input-count"))?, b"1");
            assert_eq!(
                std::fs::read(root.path.join("resized-geometry"))?,
                b"36x120"
            );
            if explicit_finish {
                let output = session.finish()?;
                assert!(output.eof);
                assert_eq!(output.dropped, 0);
                assert!(session.input(b"no-second-input".to_vec()).is_err());
                assert!(session.resize(24, 80).is_err());
            }
            drop(session);
            Session::retry_retained()?;
            assert!(RETAINED.lock().unwrap().is_empty());
            assert!(!BUSY.load(Ordering::Acquire));
            assert!(TcpStream::connect_timeout(&address, Duration::from_millis(20)).is_err());
            let _released = TcpListener::bind(address)?;
            root.accepted = true;
        }
        Ok(())
    }
    #[test]
    #[ignore = "private supervisor-loss fixture, owned by the generated outer Job"]
    fn console_owner() {
        let root = Root {
            path: PathBuf::from(std::env::var("CONPTY_FIXTURE_ROOT").unwrap()),
            accepted: false,
        };
        let address = std::env::var("CONPTY_FIXTURE_ADDRESS")
            .unwrap()
            .parse()
            .unwrap();
        let session = Session::spawn(&spec(&root, address), 24, 80).unwrap();
        let original = session
            .0
            .as_ref()
            .unwrap()
            .child
            .as_ref()
            .unwrap()
            .state
            .as_ref()
            .unwrap()
            .process
            .as_raw_handle();
        // Ephemeral locator over this original helper's pipe, never a PID.
        println!("\r\nconpty-original-handle={}", original as usize);
        std::io::stdout().flush().unwrap();
        loop {
            thread::sleep(Duration::from_secs(1));
        }
    }

    #[test]
    fn abrupt_original_supervisor_loss_kills_native_job_without_outer_cleanup_masking(
    ) -> io::Result<()> {
        use std::{
            io::{BufRead, BufReader},
            os::windows::io::{FromRawHandle, OwnedHandle},
            sync::mpsc,
        };
        use windows_sys::Win32::{Foundation::DuplicateHandle, System::Threading::*};
        let _fixture = super::super::FIXTURE_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut root = Root {
            path: tempfile::tempdir()?.keep().canonicalize()?,
            accepted: false,
        };
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        drop(listener);
        let mut launch = spec(&root, address);
        launch.args = vec![
            "--exact".into(),
            "custody::pty_windows::session::host_tests::console_owner".into(),
            "--ignored".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ];
        launch.env.insert(
            "CONPTY_FIXTURE_ROOT".into(),
            root.path.to_str().unwrap().into(),
        );
        // Outer ordinary Job protects failure cleanup. Do not terminate it
        // until native kill-on-close has independently passed the observations.
        let mut outer = super::super::super::Tree::spawn(&launch)?;
        let stdout = outer.child().stdout.take().unwrap();
        let (send, receive) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            let result = (|| -> io::Result<usize> {
                let mut reader = BufReader::new(stdout).take(16384);
                let mut line = String::new();
                while reader.read_line(&mut line)? != 0 {
                    if let Some((_, value)) = line.split_once("conpty-original-handle=") {
                        if !line.ends_with('\n') {
                            return Err(io::Error::other("incomplete native locator"));
                        }
                        return value
                            .trim()
                            .parse()
                            .map_err(|_| io::Error::other("invalid native locator"));
                    }
                    line.clear();
                }
                Err(io::Error::other("missing native locator"))
            })();
            let _ = send.send(result);
        });
        let locator = receive
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| io::Error::other("native owner readiness deadline"))??;
        reader
            .join()
            .map_err(|_| io::Error::other("native locator reader failed"))?;
        let mut observed = std::ptr::null_mut();
        if unsafe {
            DuplicateHandle(
                outer.child().as_raw_handle(),
                locator as super::super::Handle,
                GetCurrentProcess(),
                &mut observed,
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                0,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let observed = unsafe { OwnedHandle::from_raw_handle(observed) };
        assert_eq!(
            unsafe { WaitForSingleObject(observed.as_raw_handle(), 0) },
            258
        );
        wait_for(|| {
            std::fs::read(root.path.join("initial-geometry")).is_ok_and(|value| value == b"24x80")
                && TcpStream::connect_timeout(&address, Duration::from_millis(20)).is_ok()
        });
        outer.child().kill()?;
        outer.child().wait()?;
        assert_eq!(
            unsafe { WaitForSingleObject(observed.as_raw_handle(), 5000) },
            0
        );
        wait_for(|| TcpStream::connect_timeout(&address, Duration::from_millis(20)).is_err());
        let released = TcpListener::bind(address)?;
        assert!(!root.path.join("observed-input").exists());
        assert!(!root.path.join("input-count").exists());
        drop(released);
        outer.stop()?;
        root.accepted = true;
        Ok(())
    }
}
