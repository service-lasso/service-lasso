//! Explicit trusted process launch and private-pipe custody. No PID adoption API.
pub mod output;
pub mod task;
#[cfg(target_os = "linux")]
pub mod terminal;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
pub const MAX_FRAME: usize = 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub lease_path: Option<PathBuf>,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub ports: Vec<SocketAddr>,
    pub health: Option<TcpHealth>,
    pub log_capacity: usize,
    pub startup_timeout_ms: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TcpHealth {
    pub address: SocketAddr,
    pub expected: Vec<u8>,
}

fn validate_reservations(ports: &[SocketAddr], held: &[TcpListener]) -> io::Result<()> {
    if ports.len() != held.len() {
        return Err(failure("endpoint reservation mismatch"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (expected, listener) in ports.iter().zip(held) {
        if !seen.insert(*expected) || listener.local_addr()? != *expected {
            return Err(failure("endpoint reservation mismatch"));
        }
    }
    Ok(())
}
/// Distinguishes an owned Windows job termination from ordinary exit code 1.
pub const WINDOWS_STOP_EXIT_CODE: u32 = 0x4c53_4f50;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopWitness {
    Stopped,
    Exited,
    Crashed,
    Ambiguous,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_witness: Option<StopWitness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct: Option<DirectStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<output::Window>,
    pub pid: u32,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_dropped: u64,
    pub stderr_dropped: u64,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DirectStatus {
    Available,
    Unavailable,
    Busy,
    Accepted { bytes: usize, appended: bool },
}

pub fn valid_direct_input(input: &str) -> bool {
    // ECMAScript trim includes BOM and excludes NEXT LINE.
    input
        .chars()
        .any(|c| c == '\u{85}' || (!c.is_whitespace() && c != '\u{feff}'))
        && !input.contains('\0')
        && input.encode_utf16().count() <= 2048
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    #[cfg(target_os = "linux")]
    LaunchDirect(Box<LaunchSpec>),
    #[cfg(target_os = "linux")]
    Direct(Option<String>),
    Launch(Box<LaunchSpec>),
    #[cfg(target_os = "linux")]
    LaunchTerminal(Box<LaunchSpec>, u16, u16),
    #[cfg(target_os = "linux")]
    Input(Vec<u8>),
    #[cfg(target_os = "linux")]
    Resize(u16, u16),
    #[cfg(target_os = "linux")]
    Screen,
    Status,
    Stop,
    FinishTask,
}
/// Private finite-task bytes. Deliberately neither Debug nor Serialize.
pub struct TaskOutput {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
impl TaskOutput {
    pub fn stdout(&self) -> &[u8] {
        &self.stdout
    }
    pub fn stderr(&self) -> &[u8] {
        &self.stderr
    }
}
#[derive(Serialize, Deserialize)]
pub struct Reply {
    pub snapshot: Option<Snapshot>,
    pub error: Option<String>,
}
fn teardown_phase(error: &io::Error) -> Option<&'static str> {
    match error.to_string().as_str() {
        "process tree teardown unconfirmed" => Some("process-tree"),
        "custody marker truncation unconfirmed" => Some("marker-truncate"),
        "custody marker sync unconfirmed" => Some("marker-sync"),
        "capture closure unconfirmed" => Some("capture-eof"),
        "stdout EOF unconfirmed" => Some("stdout-eof"),
        "stderr EOF unconfirmed" => Some("stderr-eof"),
        "stdout EOF acknowledgment missing" => Some("stdout-eof-channel"),
        "stderr EOF acknowledgment missing" => Some("stderr-eof-channel"),
        "stdout EOF deadline" => Some("stdout-eof-timeout"),
        "stderr EOF deadline" => Some("stderr-eof-timeout"),
        _ => None,
    }
}
pub fn failure(s: impl Into<String>) -> io::Error {
    io::Error::other(s.into())
}
pub fn read_frame(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Err(failure("custody pipe EOF"));
        }
        let count = bytes
            .iter()
            .position(|b| *b == b'\n')
            .map(|p| p + 1)
            .unwrap_or(bytes.len());
        if result.len() + count > MAX_FRAME {
            return Err(failure("custody frame exceeds bound"));
        }
        result.extend_from_slice(&bytes[..count]);
        reader.consume(count);
        if result.last() == Some(&b'\n') {
            return Ok(result);
        }
    }
}
pub fn write_frame(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() >= MAX_FRAME {
        return Err(failure("custody frame exceeds bound"));
    }
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()
}
impl LaunchSpec {
    pub fn validate(&self) -> io::Result<()> {
        if self.lease_path.as_ref().is_some_and(|p| !p.is_absolute()) {
            return Err(failure("absolute trusted lease path required"));
        }
        if !self.program.is_absolute()
            || !self.program.is_file()
            || !self.cwd.is_absolute()
            || !self.cwd.is_dir()
        {
            return Err(failure("absolute existing program and cwd required"));
        }
        if !(1..=65536).contains(&self.log_capacity)
            || !(1..=30000).contains(&self.startup_timeout_ms)
            || self.args.len() > 1024
            || self.env.len() > 1024
            || self.ports.len() > 32
        {
            return Err(failure("launch bounds exceeded"));
        }
        if self
            .ports
            .iter()
            .any(|p| !p.ip().is_loopback() || p.port() == 0)
        {
            return Err(failure("explicit loopback nonzero ports required"));
        }
        if let Some(h) = &self.health {
            h.validate()?;
        }
        Ok(())
    }
}
impl TcpHealth {
    fn validate(&self) -> io::Result<()> {
        if !self.address.ip().is_loopback()
            || self.address.port() == 0
            || self.expected.is_empty()
            || self.expected.len() > 4096
        {
            return Err(failure("bounded loopback health identity required"));
        }
        Ok(())
    }
}
/// Move this owner into the supervisor actor. Dropping it revokes the pipe lease.
pub struct OwnedService {
    launch_pid: u32,
    child: Child,
    input: Option<ChildStdin>,
    replies: Receiver<io::Result<Reply>>,
    closed: bool,
    poisoned: bool,
}
impl OwnedService {
    /// Run a bounded one-shot task. A process may finish before the first
    /// status request. A zero exit still requires confirmed tree teardown.
    pub fn run_task(custodian: &Path, spec: LaunchSpec, timeout: Duration) -> io::Result<()> {
        Self::task(custodian, spec, timeout, false).map(|_| ())
    }
    /// Consume private output only after definitive tree and pipe closure.
    /// Overflow and any failed task return no output; callers must never log it.
    pub fn run_task_output(
        custodian: &Path,
        spec: LaunchSpec,
        timeout: Duration,
    ) -> io::Result<TaskOutput> {
        Self::task(custodian, spec, timeout, true)
    }
    fn task(
        custodian: &Path,
        spec: LaunchSpec,
        timeout: Duration,
        capture: bool,
    ) -> io::Result<TaskOutput> {
        if timeout.is_zero()
            || timeout > Duration::from_secs(300)
            || spec.health.is_some()
            || !spec.ports.is_empty()
        {
            return Err(failure("invalid task bounds"));
        }
        let deadline = Instant::now() + timeout;
        let mut owner = Self::launch(custodian, &spec, deadline)?;
        loop {
            if Instant::now() >= deadline {
                owner.stop()?;
                return Err(failure("task deadline"));
            }
            let state = owner.request_before(Request::Status, deadline)?;
            if !state.running {
                if state.exit_code != Some(0) {
                    owner.stop()?;
                    return Err(failure("task failed"));
                }
                if !capture {
                    owner.stop()?;
                    return Ok(TaskOutput {
                        stdout: Vec::new(),
                        stderr: Vec::new(),
                    });
                }
                let final_state = owner.finish_task()?;
                if final_state.running
                    || final_state.pid != state.pid
                    || final_state.exit_code != Some(0)
                    || final_state.stdout_dropped != 0
                    || final_state.stderr_dropped != 0
                {
                    return Err(failure("task output incomplete"));
                }
                return Ok(TaskOutput {
                    stdout: final_state.stdout,
                    stderr: final_state.stderr,
                });
            }
            if Instant::now() >= deadline {
                owner.stop()?;
                return Err(failure("task deadline"));
            }
            thread::sleep(
                Duration::from_millis(10).min(deadline.saturating_duration_since(Instant::now())),
            );
        }
    }
    fn launch(custodian: &Path, spec: &LaunchSpec, deadline: Instant) -> io::Result<Self> {
        Self::launch_request(
            custodian,
            spec,
            deadline,
            Request::Launch(Box::new(spec.clone())),
        )
    }
    fn launch_request(
        custodian: &Path,
        spec: &LaunchSpec,
        deadline: Instant,
        request: Request,
    ) -> io::Result<Self> {
        Self::launch_request_with_reservations(custodian, spec, deadline, request, None)
    }
    fn launch_request_with_reservations(
        custodian: &Path,
        spec: &LaunchSpec,
        deadline: Instant,
        request: Request,
        held: Option<Vec<TcpListener>>,
    ) -> io::Result<Self> {
        spec.validate()?;
        if !custodian.is_absolute() {
            return Err(failure("absolute trusted custodian required"));
        }
        // Keep all successful reservations until the collision check is complete.
        let reservations: Vec<_> = match held {
            Some(held) => {
                validate_reservations(&spec.ports, &held)?;
                held
            }
            None => spec
                .ports
                .iter()
                .map(TcpListener::bind)
                .collect::<io::Result<_>>()?,
        };
        let deadline =
            deadline.min(Instant::now() + Duration::from_millis(spec.startup_timeout_ms));
        let mut command = Command::new(custodian);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Gateway console events must not bypass the private Stop/EOF protocol.
            command.creation_flags(0x00000200); // CREATE_NEW_PROCESS_GROUP
        }
        let mut child = command.spawn()?;
        let input = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| failure("missing custody output"))?;
        let (tx, replies) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let reply = read_frame(&mut reader)
                    .and_then(|v| serde_json::from_slice(&v).map_err(Into::into));
                let failed = reply.is_err();
                if tx.send(reply).is_err() || failed {
                    break;
                }
            }
        });
        let mut owner = Self {
            launch_pid: 0,
            child,
            input,
            replies,
            closed: false,
            poisoned: false,
        };
        drop(reservations);
        owner.launch_pid = owner.request_before(request, deadline)?.pid;
        Ok(owner)
    }
    pub fn start(custodian: &Path, spec: LaunchSpec) -> io::Result<Self> {
        let request = Request::Launch(Box::new(spec.clone()));
        Self::start_request(custodian, spec, request)
    }

    /// Start with exact, already-held endpoint reservations from a trusted in-process owner.
    pub fn start_with_reservations(
        custodian: &Path,
        spec: LaunchSpec,
        reservations: Vec<TcpListener>,
    ) -> io::Result<Self> {
        let request = Request::Launch(Box::new(spec.clone()));
        Self::start_request_with_reservations(custodian, spec, request, Some(reservations))
    }

    #[cfg(target_os = "linux")]
    pub fn start_direct(custodian: &Path, spec: LaunchSpec) -> io::Result<Self> {
        let request = Request::LaunchDirect(Box::new(spec.clone()));
        Self::start_request(custodian, spec, request)
    }

    #[cfg(target_os = "linux")]
    pub fn direct(&mut self, input: Option<&str>) -> io::Result<DirectStatus> {
        if input.is_some_and(|s| !valid_direct_input(s)) {
            return Err(failure("invalid service input"));
        }
        self.request(Request::Direct(input.map(String::from)))?
            .direct
            .ok_or_else(|| failure("missing stdin result"))
    }

    fn start_request(custodian: &Path, spec: LaunchSpec, request: Request) -> io::Result<Self> {
        Self::start_request_with_reservations(custodian, spec, request, None)
    }
    fn start_request_with_reservations(
        custodian: &Path,
        spec: LaunchSpec,
        request: Request,
        reservations: Option<Vec<TcpListener>>,
    ) -> io::Result<Self> {
        spec.validate()?;
        let deadline = Instant::now() + Duration::from_millis(spec.startup_timeout_ms);
        let mut owner = Self::launch_request_with_reservations(
            custodian,
            &spec,
            deadline,
            request,
            reservations,
        )?;
        loop {
            let status = owner.request_before(Request::Status, deadline)?;
            if !status.running {
                return Err(failure("service exited before readiness"));
            }
            let healthy = match &spec.health {
                None => true,
                Some(h) => probe(
                    h,
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(50)),
                )
                .is_ok(),
            };
            if healthy && Instant::now() <= deadline {
                return Ok(owner);
            }
            if Instant::now() >= deadline {
                owner.stop()?;
                return Err(failure("service readiness deadline"));
            }
            thread::sleep(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(10)),
            );
        }
    }
    fn request(&mut self, request: Request) -> io::Result<Snapshot> {
        self.request_before(request, Instant::now() + Duration::from_secs(5))
    }
    fn request_before(&mut self, request: Request, deadline: Instant) -> io::Result<Snapshot> {
        let deadline = deadline.min(Instant::now() + Duration::from_secs(5));
        if self.poisoned {
            return Err(failure("custody channel poisoned; teardown unconfirmed"));
        }
        let result = (|| {
            if Instant::now() >= deadline {
                return Err(failure("custody response deadline"));
            }
            let input = self
                .input
                .as_mut()
                .ok_or_else(|| failure("custody closed"))?;
            write_frame(input, &request)?;
            let reply = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| failure("custody response deadline"))??;
            if Instant::now() > deadline {
                return Err(failure("custody response deadline"));
            }
            if let Some(error) = reply.error {
                return Err(failure(error));
            }
            reply
                .snapshot
                .ok_or_else(|| failure("missing custody snapshot"))
        })();
        if result.is_err() {
            self.poisoned = true;
            self.input.take();
        }
        result
    }
    fn finish_task(&mut self) -> io::Result<Snapshot> {
        let result = self.request(Request::FinishTask);
        self.input.take();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait()? {
                self.closed = true;
                return if status.success() {
                    result
                } else {
                    Err(failure("task custodian did not exit successfully"))
                };
            }
            if Instant::now() >= deadline {
                return Err(failure(
                    "task custodian teardown deadline; custody retained",
                ));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    pub fn status(&mut self) -> io::Result<Snapshot> {
        self.request(Request::Status)
    }
    pub fn stop(&mut self) -> io::Result<()> {
        if self.closed {
            return if self.poisoned {
                Err(failure("custody channel poisoned; teardown unconfirmed"))
            } else {
                Ok(())
            };
        }
        self.stop_snapshot().map(|_| ())
    }
    /// Final private capture only after confirmed descendant teardown and EOF.
    pub fn stop_snapshot(&mut self) -> io::Result<Snapshot> {
        if self.closed {
            return Err(failure(
                "custody already closed; final snapshot unavailable",
            ));
        }
        let result = self.request(Request::Stop);
        self.input.take();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait()? {
                self.closed = true;
                return if status.success() {
                    result
                } else {
                    {
                        self.poisoned = true;
                        Err(failure(
                            match result.as_ref().err().and_then(teardown_phase) {
                                Some(phase) => {
                                    format!("custodian did not exit successfully ({phase})")
                                }
                                None => "custodian did not exit successfully".into(),
                            },
                        ))
                    }
                };
            }
            if Instant::now() >= deadline {
                return Err(failure("custodian teardown deadline; custody retained"));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for OwnedService {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.stop();
            self.input.take();
        }
    }
}
pub fn probe(health: &TcpHealth, timeout: Duration) -> io::Result<()> {
    use std::io::Read;
    health.validate()?;
    if timeout.is_zero() || timeout > Duration::from_secs(30) {
        return Err(failure("invalid health budget"));
    }
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| failure("invalid health deadline"))?;
    let mut stream = TcpStream::connect_timeout(&health.address, timeout)?;
    let mut actual = vec![0; health.expected.len()];
    let mut offset = 0;
    while offset < actual.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "health deadline"));
        }
        stream.set_read_timeout(Some(remaining))?;
        let count = stream.read(&mut actual[offset..])?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "incomplete health identity",
            ));
        }
        offset += count;
    }
    if Instant::now() > deadline {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "health deadline"));
    }
    if actual != health.expected {
        return Err(failure("health identity mismatch"));
    }
    Ok(())
}

#[cfg(test)]
mod teardown_phase_privacy_tests {
    use super::*;
    #[test]
    fn unknown_or_suffixed_private_errors_are_not_reported() {
        assert_eq!(
            teardown_phase(&failure("stdout EOF deadline")),
            Some("stdout-eof-timeout")
        );
        assert_eq!(
            teardown_phase(&failure("PRIVATE-CANARY/path and service output")),
            None
        );
        assert_eq!(
            teardown_phase(&failure("stdout EOF deadline PRIVATE-CANARY")),
            None
        );
    }
}
