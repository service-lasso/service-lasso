//! SPEC-2194 R2: trusted local disposable engine recovery, never installed runtime.
use super::{error, probe, OwnedChild, DEADLINE};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{self, BufRead, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const IO_WAIT: Duration = Duration::from_millis(300);
const LIMIT: usize = 1024 * 1024;
const HEADER: &str = "x-service-lasso-admin-token";

#[derive(Clone)]
struct Route {
    address: SocketAddr,
    token: String,
    generation: u64,
    pid: u32,
}

/// One bounded HTTP/1.1 read, with no request body or pipelining.
fn request(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_WAIT))?;
    stream.set_write_timeout(Some(IO_WAIT))?;
    let mut bytes = Vec::new();
    let until = Instant::now() + IO_WAIT;
    loop {
        let mut byte = [0];
        if Instant::now() >= until {
            return Err(error("request deadline"));
        }
        if stream.read(&mut byte)? == 0 {
            return Err(error("request EOF"));
        }
        bytes.push(byte[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            return Ok(bytes);
        }
        if bytes.len() >= 16384 {
            return Err(error("request limit"));
        }
    }
}

fn reply(stream: &mut TcpStream, status: u16, value: Value) -> io::Result<()> {
    let body = value.to_string();
    write!(stream, "HTTP/1.1 {status} Result\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len())
}

fn get(route: &Route, path: &str) -> io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect_timeout(&route.address, IO_WAIT)?;
    stream.set_write_timeout(Some(IO_WAIT))?;
    stream.set_read_timeout(Some(IO_WAIT))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {}\r\n{HEADER}: {}\r\nConnection: close\r\n\r\n",
        route.address, route.token
    )?;
    let mut bytes = Vec::new();
    let until = Instant::now() + IO_WAIT;
    while bytes.len() <= LIMIT {
        if Instant::now() >= until {
            return Err(error("response deadline"));
        }
        let mut buffer = [0; 4096];
        let count = stream.read(&mut buffer)?;
        if count == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    Err(error("response limit"))
}

fn health(route: &Route) -> io::Result<()> {
    let bytes = get(route, "/__lasso/health")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| error("invalid health"))?;
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| error("invalid health HTTP"))?;
    if !head.starts_with("HTTP/1.1 200 ") {
        return Err(error("health refused"));
    }
    let value: Value = serde_json::from_str(body).map_err(|_| error("invalid health JSON"))?;
    if value != json!({"generation":route.generation,"pid":route.pid,"ready":true}) {
        return Err(error("health identity mismatch"));
    }
    Ok(())
}

fn serve(mut stream: TcpStream, routes: &Arc<Mutex<Option<Route>>>, token: &str) {
    let result = (|| -> io::Result<()> {
        let bytes = request(&mut stream)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| error("invalid request"))?;
        let mut lines = text.split("\r\n");
        let first: Vec<_> = lines.next().unwrap_or("").split_whitespace().collect();
        let mut auth = Vec::new();
        let mut body = false;
        for line in lines.filter(|line| !line.is_empty()) {
            let (key, value) = line
                .split_once(':')
                .ok_or_else(|| error("invalid header"))?;
            if key.eq_ignore_ascii_case(HEADER) {
                auth.push(value.trim());
            }
            if key.eq_ignore_ascii_case("transfer-encoding")
                || (key.eq_ignore_ascii_case("content-length") && value.trim() != "0")
            {
                body = true;
            }
        }
        if auth.len() != 1 || auth[0] != token {
            return reply(&mut stream, 401, json!({"error":"unauthorized"}));
        }
        if first.len() != 3
            || first[0] != "GET"
            || first[2] != "HTTP/1.1"
            || !first[1].starts_with('/')
            || first[1].starts_with("//")
            || body
        {
            return reply(&mut stream, 405, json!({"error":"read_only"}));
        }
        let route = routes.lock().unwrap().clone();
        match route {
            Some(route) => match get(&route, first[1]) {
                Ok(bytes) => {
                    // Do not return data from a generation revoked while this request ran.
                    let current = routes.lock().unwrap();
                    if current.as_ref().map(|r| r.generation) == Some(route.generation) {
                        stream.write_all(&bytes)
                    } else {
                        reply(&mut stream, 503, json!({"error":"engine unavailable"}))
                    }
                }
                Err(_) => reply(&mut stream, 503, json!({"error":"engine unavailable"})),
            },
            None => reply(&mut stream, 503, json!({"error":"engine unavailable"})),
        }
    })();
    if result.is_err() {
        let _ = reply(&mut stream, 400, json!({"error":"invalid request"}));
    }
}

struct Proxy {
    address: SocketAddr,
    routes: Arc<Mutex<Option<Route>>>,
    stop: mpsc::Sender<()>,
    join: Option<thread::JoinHandle<()>>,
}
impl Proxy {
    fn start(token: String) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let routes = Arc::new(Mutex::new(None));
        let shared = routes.clone();
        let (stop, done) = mpsc::channel();
        let join = thread::spawn(move || loop {
            if done.try_recv().is_ok() {
                break;
            }
            match listener.accept() {
                Ok((stream, _)) => serve(stream, &shared, &token),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        });
        Ok(Self {
            address,
            routes,
            stop,
            join: Some(join),
        })
    }
}
impl Drop for Proxy {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[derive(Clone)]
struct Selection {
    engine: PathBuf,
    snapshot: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    action: String,
    generation: u64,
    engine: Option<PathBuf>,
    snapshot: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ready {
    api: String,
    mode: String,
    generation: u64,
    pid: u32,
}

struct Recovery {
    proxy: Proxy,
    worker: OwnedChild,
    worker_address: SocketAddr,
    identity: String,
    engine: Option<OwnedChild>,
    healthy: Selection,
    generation: u64,
    attempts: VecDeque<Instant>,
    exhausted: bool,
    failed_starts: u8,
    delay: Duration,
}
impl Recovery {
    fn event(&self, event: &str) -> io::Result<()> {
        println!(
            "{}",
            json!({"event":event,"api":format!("http://{}",self.proxy.address),"generation":self.generation,"enginePid":self.engine.as_ref().map(|e|e.child.id()),"workerPid":self.worker.child.id(),"workerAddress":self.worker_address.to_string(),"workerIdentity":self.identity})
        );
        io::stdout().flush()
    }
    fn revoke(&mut self) -> io::Result<()> {
        *self.proxy.routes.lock().unwrap() = None;
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| error("generation exhausted"))?;
        if let Some(mut engine) = self.engine.take() {
            engine.stop()?;
        }
        Ok(())
    }
    fn launch(&mut self, selection: &Selection) -> io::Result<()> {
        // Fresh credential stays only in private child environment and proxy memory.
        let mut entropy = [0u8; 32];
        getrandom::fill(&mut entropy)
            .map_err(|_| error("private credential entropy unavailable"))?;
        let token: String = entropy.iter().map(|byte| format!("{byte:02x}")).collect();
        let generation = self.generation.to_string();
        let mut child =
            CommandExt::spawn(&selection.engine, &selection.snapshot, &generation, &token)?;
        let ready: Ready = serde_json::from_str(&child.line(Duration::from_secs(2))?)
            .map_err(|_| error("invalid engine readiness"))?;
        let origin = ready
            .api
            .strip_prefix("http://")
            .ok_or_else(|| error("invalid origin"))?;
        let address: SocketAddr = origin.parse().map_err(|_| error("invalid origin"))?;
        if !matches!(address.ip(),std::net::IpAddr::V4(ip) if ip==std::net::Ipv4Addr::LOCALHOST)
            || address.port() == 0
            || ready.mode != "supervised"
            || ready.generation != self.generation
            || ready.pid != child.child.id()
        {
            return Err(error("engine identity mismatch"));
        }
        let route = Route {
            address,
            token,
            generation: self.generation,
            pid: ready.pid,
        };
        health(&route)?;
        // A candidate must remain alive and answer a second actual health request.
        thread::sleep(Duration::from_millis(100));
        if child.child.try_wait()?.is_some() {
            return Err(error("engine exited after readiness"));
        }
        health(&route)?;
        self.engine = Some(child);
        *self.proxy.routes.lock().unwrap() = Some(route);
        Ok(())
    }
    fn recover(&mut self) -> io::Result<()> {
        self.revoke()?;
        self.event("recovering")?;
        let now = Instant::now();
        while self
            .attempts
            .front()
            .is_some_and(|time| now.duration_since(*time) > Duration::from_secs(10))
        {
            self.attempts.pop_front();
        }
        if self.attempts.len() >= 3 || self.failed_starts >= 3 {
            self.exhausted = true;
            return self.event("exhausted");
        }
        self.attempts.push_back(now);
        thread::sleep(self.delay + Duration::from_millis(100 * self.attempts.len() as u64));
        let selection = self.healthy.clone();
        if self.launch(&selection).is_ok() {
            self.failed_starts = 0;
            self.event("recovered")
        } else {
            self.failed_starts += 1;
            self.event("retrying")
        }
    }
    fn activate(&mut self, selection: Selection) -> io::Result<()> {
        let previous = self.healthy.clone();
        self.revoke()?;
        self.event("activating")?;
        thread::sleep(self.delay);
        if self.launch(&selection).is_ok() {
            self.healthy = selection;
            self.failed_starts = 0;
            self.event("activated")
        } else {
            self.revoke()?;
            self.event("rollback")?;
            thread::sleep(self.delay);
            if self.launch(&previous).is_ok() {
                self.event("rolled_back")
            } else {
                self.exhausted = true;
                self.event("exhausted")
            }
        }
    }
}
impl Drop for Recovery {
    fn drop(&mut self) {
        let _ = self.revoke();
        let _ = self.worker.stop();
    }
}

// Explicit environment for this owned child, never global environment mutation.
struct CommandExt;
impl CommandExt {
    fn spawn(
        engine: &Path,
        snapshot: &Path,
        generation: &str,
        token: &str,
    ) -> io::Result<OwnedChild> {
        let mut child = std::process::Command::new(engine)
            .arg("supervised")
            .arg(snapshot)
            .arg(generation)
            .env("LASSO_PROTOTYPE_TOKEN", token)
            .env_remove("SERVICE_LASSO_API_TOKEN")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let input = child.stdin.take();
        let output = child
            .stdout
            .take()
            .ok_or_else(|| error("missing engine stdout"))?;
        let (sender, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            // Bound readiness output; no unbounded newline allocation from a candidate.
            let mut reader = io::BufReader::new(output);
            let mut bytes = Vec::new();
            let result = reader.by_ref().take(16385).read_until(b'\n', &mut bytes);
            let line = match result {
                Ok(_) if bytes.len() <= 16384 && bytes.ends_with(b"\n") => {
                    String::from_utf8(bytes).map_err(|_| error("invalid readiness UTF8"))
                }
                _ => Err(error("readiness limit or EOF")),
            };
            let _ = sender.send(line);
            // Drain bounded chunks until EOF, preserving child stdout lifetime.
            let _ = io::copy(&mut reader, &mut io::sink());
        });
        Ok(OwnedChild {
            child,
            input,
            lines,
            reader: Some(reader),
        })
    }
}

pub fn run(engine: &Path, snapshot: &Path) -> io::Result<()> {
    let token =
        std::env::var("LASSO_PROTOTYPE_TOKEN").map_err(|_| error("missing prototype token"))?;
    if token.is_empty() || token.len() > 8192 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(error("invalid prototype token"));
    }
    let delay = std::env::var("LASSO_RECOVERY_DELAY_MS")
        .ok()
        .map(|s| s.parse::<u64>().map_err(|_| error("invalid delay")))
        .transpose()?
        .unwrap_or(0);
    if delay > 8000 {
        return Err(error("delay limit"));
    }
    let proxy = Proxy::start(token)?;
    let worker = OwnedChild::spawn(&std::env::current_exe()?, &["worker"])?;
    let line = worker.line(DEADLINE)?;
    let fields: Vec<_> = line.split_whitespace().collect();
    if fields.len() != 3 || fields[0] != "READY" {
        return Err(error("invalid worker readiness"));
    }
    let worker_address: SocketAddr = fields[1]
        .parse()
        .map_err(|_| error("invalid worker address"))?;
    if !worker_address.ip().is_loopback() {
        return Err(error("invalid worker loopback"));
    }
    let identity = fields[2].to_owned();
    if probe(worker_address, DEADLINE)? != format!("{identity}\n") {
        return Err(error("worker identity mismatch"));
    }
    let healthy = Selection {
        engine: engine.to_owned(),
        snapshot: snapshot.to_owned(),
    };
    let mut recovery = Recovery {
        proxy,
        worker,
        worker_address,
        identity,
        engine: None,
        healthy: healthy.clone(),
        generation: 1,
        attempts: VecDeque::new(),
        exhausted: false,
        failed_starts: 0,
        delay: Duration::from_millis(delay),
    };
    recovery.launch(&healthy)?;
    recovery.event("ready")?;
    let (sender, controls) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = io::stdin().lock();
        loop {
            let mut line = Vec::new();
            match reader.by_ref().take(16385).read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) if line.len() <= 16384 && line.ends_with(b"\n") => {
                    if sender
                        .send(serde_json::from_slice::<Control>(&line).ok())
                        .is_err()
                    {
                        return;
                    }
                }
                _ => break,
            }
        }
    });
    loop {
        match controls.recv_timeout(Duration::from_millis(20)) {
            Ok(Some(control)) => {
                if control.generation != recovery.generation {
                    recovery.event("rejected")?;
                } else {
                    match control.action.as_str() {
                        "shutdown" if control.engine.is_none() && control.snapshot.is_none() => {
                            recovery.revoke()?;
                            recovery.worker.stop()?;
                            recovery.event("shutdown")?;
                            break;
                        }
                        "crash"
                            if control.engine.is_none()
                                && control.snapshot.is_none()
                                && recovery.engine.is_some() =>
                        {
                            recovery.engine.as_mut().unwrap().child.kill()?;
                        }
                        "activate" if !recovery.exhausted => {
                            let selection = Selection {
                                engine: control
                                    .engine
                                    .unwrap_or_else(|| recovery.healthy.engine.clone()),
                                snapshot: control
                                    .snapshot
                                    .unwrap_or_else(|| recovery.healthy.snapshot.clone()),
                            };
                            recovery.activate(selection)?;
                        }
                        _ => recovery.event("rejected")?,
                    }
                }
            }
            Ok(None) => recovery.event("rejected")?,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if !recovery.exhausted
            && (recovery.engine.is_none()
                || recovery
                    .engine
                    .as_mut()
                    .unwrap()
                    .child
                    .try_wait()?
                    .is_some())
        {
            recovery.recover()?;
        }
    }
    Ok(())
}
