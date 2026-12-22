//! Disposable process-ownership experiment for SPEC-2185 R3, never a workspace runtime.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

pub const DEADLINE: Duration = Duration::from_secs(5);

fn error(message: &str) -> io::Error {
    io::Error::other(message)
}

// The handle, never a PID lookup, is termination authority. Fixtures create no descendants.
struct OwnedChild {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<io::Result<String>>,
    reader: Option<thread::JoinHandle<()>>,
}

impl OwnedChild {
    fn spawn(executable: &Path, args: &[&str]) -> io::Result<Self> {
        let mut child = Command::new(executable)
            .args(args)
            .env_remove("LASSO_PROTOTYPE_TOKEN")
            .env_remove("SERVICE_LASSO_API_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take();
        let output = child.stdout.take().ok_or_else(|| error("missing stdout"))?;
        let (sender, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            lines,
            reader: Some(reader),
        })
    }

    fn line(&self, timeout: Duration) -> io::Result<String> {
        self.lines
            .recv_timeout(timeout)
            .map_err(|_| error("child reply timeout or EOF"))?
    }

    fn send(&mut self, line: &str) -> io::Result<()> {
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| error("closed child control pipe"))?;
        writeln!(input, "{line}")?;
        input.flush()
    }

    fn stop(&mut self) -> io::Result<()> {
        self.input.take(); // EOF is the fixture's cooperative lifetime signal.
        let until = Instant::now() + Duration::from_millis(200);
        loop {
            if self.child.try_wait()?.is_some() {
                if let Some(reader) = self.reader.take() {
                    reader.join().map_err(|_| error("stdout reader panicked"))?;
                }
                return Ok(());
            }
            if Instant::now() >= until {
                self.child.kill()?;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let until = Instant::now() + DEADLINE;
        while Instant::now() < until {
            if self.child.try_wait()?.is_some() {
                if let Some(reader) = self.reader.take() {
                    reader.join().map_err(|_| error("stdout reader panicked"))?;
                }
                return Ok(());
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err(error("owned child did not exit after kill"))
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Owns only fixed disposable fixture modes of the explicitly supplied executable.
/// No arbitrary commands, workspace paths, persisted state or process adoption.
pub struct Supervisor {
    executable: std::path::PathBuf,
    worker: OwnedChild,
    engine: Option<OwnedChild>,
    generation: u64,
    address: SocketAddr,
    identity: String,
    closed: bool,
}

impl Supervisor {
    pub fn start(executable: &Path) -> io::Result<Self> {
        Self::start_with_timeout(executable, false, DEADLINE)
    }

    /// Controlled readiness fault for acceptance testing; still launches only our fixture.
    pub fn start_with_timeout(
        executable: &Path,
        stall: bool,
        timeout: Duration,
    ) -> io::Result<Self> {
        let mut worker =
            OwnedChild::spawn(executable, &[if stall { "worker-stall" } else { "worker" }])?;
        let ready = match worker.line(timeout) {
            Ok(ready) => ready,
            Err(failure) => {
                // Report readiness failure only after observing owned-child exit.
                worker.stop()?;
                return Err(failure);
            }
        };
        let mut fields = ready.split_whitespace();
        if fields.next() != Some("READY") {
            return Err(error("invalid worker readiness"));
        }
        let address = fields
            .next()
            .ok_or_else(|| error("missing address"))?
            .parse::<SocketAddr>()
            .map_err(|_| error("invalid address"))?;
        if !address.ip().is_loopback() {
            return Err(error("worker must bind loopback"));
        }
        let identity = fields
            .next()
            .ok_or_else(|| error("missing identity"))?
            .to_owned();
        let mut supervisor = Self {
            executable: executable.into(),
            worker,
            engine: None,
            generation: 0,
            address,
            identity,
            closed: false,
        };
        supervisor.replace_engine()?;
        Ok(supervisor)
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
    pub fn identity(&self) -> &str {
        &self.identity
    }
    pub fn worker_pid(&self) -> u32 {
        self.worker.child.id()
    }
    pub fn engine_pid(&self) -> Option<u32> {
        self.engine.as_ref().map(|engine| engine.child.id())
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn replace_engine(&mut self) -> io::Result<u64> {
        self.replace_engine_with_timeout(false, DEADLINE)
    }

    /// Controlled replacement-readiness fault; the old generation remains revoked.
    pub fn replace_engine_with_timeout(
        &mut self,
        stall: bool,
        timeout: Duration,
    ) -> io::Result<u64> {
        if self.closed {
            return Err(error("supervisor is shut down"));
        }
        // Revoke before stopping old engine or spawning replacement, including failed starts.
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| error("generation exhausted"))?;
        if let Some(mut engine) = self.engine.take() {
            engine.stop()?;
        }
        let generation = self.generation.to_string();
        let mut engine = OwnedChild::spawn(
            &self.executable,
            &[if stall { "engine-stall" } else { "engine" }, &generation],
        )?;
        let ready = match engine.line(timeout) {
            Ok(ready) => ready,
            Err(failure) => {
                engine.stop()?;
                return Err(failure);
            }
        };
        if ready != format!("ENGINE {}", self.generation) {
            return Err(error("invalid engine readiness"));
        }
        self.engine = Some(engine);
        Ok(self.generation)
    }

    pub fn crash_engine(&mut self) -> io::Result<()> {
        let engine = self.engine.as_mut().ok_or_else(|| error("no engine"))?;
        engine.child.kill()?;
        engine.stop()?;
        self.engine.take();
        Ok(())
    }

    /// Narrow control forwarded over the owned engine pipe. The caller's generation is
    /// checked before any action and again against the response from the real engine.
    fn request(&mut self, generation: u64, action: &str) -> io::Result<()> {
        if generation != self.generation {
            return Err(error("stale engine generation"));
        }
        if self.closed {
            return Err(error("supervisor is shut down"));
        }
        let engine = self
            .engine
            .as_mut()
            .ok_or_else(|| error("no active engine"))?;
        engine.send(&format!("{generation} {action}"))?;
        if engine.line(DEADLINE)? != format!("{generation} {action}") {
            return Err(error("engine control response mismatch"));
        }
        Ok(())
    }

    pub fn ping(&mut self, generation: u64) -> io::Result<String> {
        self.request(generation, "PING")?;
        probe(self.address, DEADLINE)
    }

    /// A genuine process action, rejected before forwarding when generation is stale.
    pub fn stop_service(&mut self, generation: u64) -> io::Result<()> {
        self.request(generation, "STOP")?;
        self.worker.stop()
    }

    pub fn shutdown(&mut self) -> io::Result<()> {
        self.closed = true;
        self.generation = self.generation.saturating_add(1);
        let engine_result = if let Some(mut engine) = self.engine.take() {
            engine.stop()
        } else {
            Ok(())
        };
        let worker_result = self.worker.stop(); // Always attempt both even if one fails.
        engine_result.and(worker_result)
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Independent bounded listener probe, with no dependency on engine control.
pub fn probe(address: SocketAddr, timeout: Duration) -> io::Result<String> {
    let stream = TcpStream::connect_timeout(&address, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    let mut bytes = Vec::new();
    stream.take(257).read_to_end(&mut bytes)?;
    if bytes.len() > 256 || !bytes.ends_with(b"\n") {
        return Err(error("invalid or incomplete worker identity"));
    }
    String::from_utf8(bytes).map_err(|_| error("invalid worker identity"))
}

/// Opt-in real-engine recovery; isolated from the original fixture API.
pub mod recovery;
