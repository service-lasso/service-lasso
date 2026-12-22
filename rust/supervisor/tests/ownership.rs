//! Native SPEC-2185 R3 proof: no mocks, shells, real workspaces or adopted PIDs.
use lasso_supervisor_experiment::{probe, Supervisor, DEADLINE};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::{Duration, Instant};

fn executable() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_lasso-supervisor-experiment"))
}

struct Fixture(Child);
impl Fixture {
    fn start() -> Self {
        Self(
            Command::new(executable())
                .arg("worker")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    fn ready(&mut self) -> String {
        let output = self.0.stdout.take().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut ready = String::new();
            let result = BufReader::new(output).read_line(&mut ready).map(|_| ready);
            let _ = sender.send(result);
        });
        receiver
            .recv_timeout(DEADLINE)
            .expect("fixture readiness deadline")
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn listener_and_identity_survive_replacements_crashes_and_stale_requests() {
    let mut unrelated = Fixture::start();
    let unrelated_ready = unrelated.ready();
    let unrelated_address = unrelated_ready
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let unrelated_identity = probe(unrelated_address, DEADLINE).unwrap();

    let mut supervisor = Supervisor::start(executable()).unwrap();
    let worker_pid = supervisor.worker_pid();
    let address = supervisor.address();
    let identity = format!("{}\n", supervisor.identity());
    assert_eq!(probe(address, DEADLINE).unwrap(), identity);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_probe = stop.clone();
    let expected = identity.clone();
    let observer = thread::spawn(move || {
        let mut requests = 0;
        while !stop_probe.load(Ordering::SeqCst) {
            assert_eq!(probe(address, DEADLINE).unwrap(), expected);
            requests += 1;
            thread::sleep(Duration::from_millis(1));
        }
        requests
    });
    for cycle in 0..20 {
        let previous = supervisor.generation();
        let engine_pid = supervisor.engine_pid().unwrap();
        if cycle % 2 == 0 {
            supervisor.crash_engine().unwrap();
            assert!(supervisor.ping(previous).is_err());
            assert_eq!(probe(address, DEADLINE).unwrap(), identity);
        }
        let current = supervisor.replace_engine().unwrap();
        assert!(current > previous);
        assert_ne!(supervisor.engine_pid(), Some(engine_pid));
        assert!(supervisor
            .ping(previous)
            .unwrap_err()
            .to_string()
            .contains("stale"));
        assert!(supervisor.stop_service(previous).is_err());
        assert_eq!(supervisor.ping(current).unwrap(), identity);
        assert_eq!(supervisor.worker_pid(), worker_pid);
    }
    stop.store(true, Ordering::SeqCst);
    assert!(observer.join().unwrap() > 0);
    supervisor.stop_service(supervisor.generation()).unwrap();
    supervisor.shutdown().unwrap();
    assert!(supervisor.replace_engine().is_err());
    assert!(probe(address, Duration::from_millis(200)).is_err());
    // Also prove actual listener release, rather than only a failed connection.
    drop(TcpListener::bind(address).unwrap());
    assert!(supervisor.ping(supervisor.generation()).is_err());
    assert!(unrelated.0.try_wait().unwrap().is_none());
    assert_eq!(
        probe(unrelated_address, DEADLINE).unwrap(),
        unrelated_identity
    );
    println!("host={} cycles=20 worker_pid={worker_pid} continuous_identity={identity:?} unrelated_untouched=true full_shutdown=true", std::env::consts::OS);
}

#[test]
fn stalled_readiness_is_bounded_and_drop_closes_listener() {
    let start = Instant::now();
    assert!(Supervisor::start_with_timeout(executable(), true, Duration::from_millis(50)).is_err());
    assert!(start.elapsed() < DEADLINE);
    let address;
    {
        let supervisor = Supervisor::start(executable()).unwrap();
        address = supervisor.address();
        assert!(probe(address, DEADLINE).is_ok());
        // Simulates caller failure/unwind, cleanup must not depend on happy-path shutdown.
    }
    assert!(probe(address, Duration::from_millis(200)).is_err());
    drop(TcpListener::bind(address).unwrap());
}

#[test]
fn unexpected_control_eof_closes_worker_lifeline() {
    // Fixture has the identical EOF lifeline used by the supervisor. Close the only
    // parent control handle without sending shutdown to exercise unexpected EOF.
    let mut fixture = Fixture::start();
    let ready = fixture.ready();
    let address = ready.split_whitespace().nth(1).unwrap().parse().unwrap();
    assert!(probe(address, DEADLINE).is_ok());
    fixture.0.stdin.take();
    let until = Instant::now() + DEADLINE;
    loop {
        if let Some(status) = fixture.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(
            Instant::now() < until,
            "worker did not exit after control EOF"
        );
        thread::sleep(Duration::from_millis(5));
    }
    assert!(probe(address, Duration::from_millis(200)).is_err());
}

#[test]
fn failed_engine_replacement_revokes_authority_preserves_service_and_recovers() {
    let mut supervisor = Supervisor::start(executable()).unwrap();
    let old = supervisor.generation();
    let address = supervisor.address();
    let identity = probe(address, DEADLINE).unwrap();
    let start = Instant::now();
    assert!(supervisor
        .replace_engine_with_timeout(true, Duration::from_millis(50))
        .is_err());
    assert!(start.elapsed() < DEADLINE);
    assert!(supervisor.engine_pid().is_none());
    assert!(supervisor.stop_service(old).is_err());
    assert!(supervisor.ping(supervisor.generation()).is_err());
    assert_eq!(probe(address, DEADLINE).unwrap(), identity);
    let current = supervisor.replace_engine().unwrap();
    assert_eq!(supervisor.ping(current).unwrap(), identity);
    supervisor.shutdown().unwrap();
    assert!(probe(address, Duration::from_millis(200)).is_err());
}
