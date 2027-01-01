//! SPEC-2202 R3 real-process proofs on native Windows and Linux.
use lasso_process::{LaunchSpec, OwnedService, TcpHealth};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
// A concurrent fork can retain even CLOEXEC listener descriptors until exec.
// Isolate all fixture allocation/spawning; preserve each scenario's concurrent actors.
static FIXTURE_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn fixture_scope() -> std::sync::MutexGuard<'static, ()> {
    FIXTURE_TESTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
fn custodian() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lasso-process-custodian"))
}
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lasso-process-fixture"))
}
fn address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn spec(mode: &str, port: Option<SocketAddr>) -> LaunchSpec {
    let mut args = vec![mode.into()];
    if let Some(p) = port {
        args.push(p.to_string());
    }
    LaunchSpec {
        program: fixture(),
        lease_path: None,
        args,
        cwd: std::env::current_dir().unwrap(),
        env: fixture_env(),
        ports: port.into_iter().collect(),
        health: port.map(|address| TcpHealth {
            address,
            expected: b"owned-health\n".to_vec(),
        }),
        log_capacity: 1024,
        startup_timeout_ms: 1500,
    }
}
fn wait_closed(address: SocketAddr) {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if TcpStream::connect_timeout(&address, Duration::from_millis(40)).is_err() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("owned listener survived cleanup");
}
#[test]
fn tree_restart_and_unrelated_safety() {
    let _fixture = fixture_scope();
    let unrelated_port = address();
    let mut unrelated =
        OwnedService::start(&custodian(), spec("health", Some(unrelated_port))).unwrap();
    let port = address();
    for _ in 0..2 {
        let mut owned = OwnedService::start(&custodian(), spec("tree", Some(port))).unwrap();
        assert!(owned.status().unwrap().running);
        assert!(TcpStream::connect(port).is_ok());
        owned.stop().unwrap();
        owned.stop().unwrap();
        wait_closed(port);
        assert!(unrelated.status().unwrap().running);
        assert!(TcpStream::connect(unrelated_port).is_ok());
    }
    unrelated.stop().unwrap();
    wait_closed(unrelated_port);
}
#[test]
fn bounded_dual_stream_output() {
    let _fixture = fixture_scope();
    let mut owner = OwnedService::start(&custodian(), spec("flood", None)).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let s = owner.status().unwrap();
        assert!(s.stdout.len() <= 1024 && s.stderr.len() <= 1024);
        if s.stdout_dropped > 100000 && s.stderr_dropped > 100000 {
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(10));
    }
    owner.stop().unwrap();
}
#[test]
fn failed_health_and_collision() {
    let _fixture = fixture_scope();
    let port = address();
    let mut s = spec("tree", Some(port));
    s.health.as_mut().unwrap().expected = b"wrong-health\n".to_vec();
    s.startup_timeout_ms = 150;
    assert!(OwnedService::start(&custodian(), s).is_err());
    wait_closed(port);
    let listener = TcpListener::bind(port).unwrap();
    assert!(OwnedService::start(&custodian(), spec("health", Some(port))).is_err());
    drop(listener);
}

#[test]
fn held_endpoint_reservations_transfer_without_rebinding() {
    let _fixture = fixture_scope();
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap();
    let mut owner =
        OwnedService::start_with_reservations(&custodian(), spec("health", Some(port)), vec![held])
            .unwrap();
    assert!(TcpStream::connect(port).is_ok());
    owner.stop().unwrap();
    wait_closed(port);
}

#[test]
fn mismatched_held_endpoint_reservations_refuse_before_spawn() {
    let _fixture = fixture_scope();
    let listener = || TcpListener::bind("127.0.0.1:0").unwrap();
    let absent_custodian = std::env::temp_dir().join("generated-no-such-custodian-2801");
    assert!(!absent_custodian.exists());
    for mode in 0..6 {
        let first = listener();
        let second = listener();
        let a = first.local_addr().unwrap();
        let b = second.local_addr().unwrap();
        let mut request = spec("health", Some(a));
        let held = match mode {
            0 => vec![],
            1 => vec![first, second],
            2 => {
                request.ports = vec![a, b];
                vec![second, first]
            }
            3 => {
                request.ports = vec![a, a];
                vec![first.try_clone().unwrap(), first]
            }
            4 => vec![second],
            _ => {
                let wildcard = TcpListener::bind("0.0.0.0:0").unwrap();
                request.ports = vec![SocketAddr::from((
                    [127, 0, 0, 1],
                    wildcard.local_addr().unwrap().port(),
                ))];
                vec![wildcard]
            }
        };
        let error = OwnedService::start_with_reservations(&absent_custodian, request, held)
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "endpoint reservation mismatch");
    }
}
#[test]
fn exited_leader_retains_descendant_custody() {
    let _fixture = fixture_scope();
    let port = address();
    let mut s = spec("orphan", Some(port));
    s.health = None;
    let result = OwnedService::start(&custodian(), s);
    if let Ok(mut owner) = result {
        thread::sleep(Duration::from_millis(100));
        assert!(!owner.status().unwrap().running);
        owner.stop().unwrap();
    }
    wait_closed(port);
}
#[test]
fn abrupt_owner_death_cleans_tree() {
    let _fixture = fixture_scope();
    let port = address();
    let mut owner = Command::new(fixture())
        .arg("owner")
        .arg(custodian())
        .arg(port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = owner.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send((result, line));
    });
    let (result, line) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    result.unwrap();
    assert!(line.starts_with("owner-ready:"), "{line}");
    assert!(TcpStream::connect(port).is_ok());
    owner.kill().unwrap();
    owner.wait().unwrap();
    wait_closed(port);
}
#[test]
fn refusal_and_send_contract() {
    let _fixture = fixture_scope();
    fn assert_send<T: Send>() {}
    assert_send::<OwnedService>();
    let mut s = spec("health", None);
    s.program = PathBuf::from("unproven-pid-123");
    assert!(OwnedService::start(&custodian(), s).is_err());
    assert!(OwnedService::start(&custodian(), spec("exit", Some(address()))).is_err());
}

#[test]
fn exclusive_lease_without_ports() {
    let _fixture = fixture_scope();
    let path = std::env::temp_dir().join(format!(
        "lasso-process-{}-{}.lease",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut s = spec("sleep", None);
    s.lease_path = Some(path.clone());
    let mut first = OwnedService::start(&custodian(), s.clone()).unwrap();
    assert!(OwnedService::start(&custodian(), s.clone()).is_err());
    assert!(first.status().unwrap().running);
    first.stop().unwrap();
    let second = OwnedService::start(&custodian(), s).unwrap();
    drop(second);
    assert!(std::fs::read(&path).unwrap().is_empty());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn host_secret_is_not_inherited() {
    let _fixture = fixture_scope();
    std::env::set_var("LASSO_PROCESS_TEST_SECRET", "host-secret-must-not-inherit");
    let mut owner = OwnedService::start(&custodian(), spec("env", None)).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let status = owner.status().unwrap();
        if !status.stdout.is_empty() {
            assert_eq!(status.stdout, b"absent\n");
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(10));
    }
    owner.stop().unwrap();
    std::env::remove_var("LASSO_PROCESS_TEST_SECRET");
}

#[test]
fn delayed_reply_poison_prevents_false_stop_success() {
    let _fixture = fixture_scope();
    let custodian = PathBuf::from(env!("CARGO_BIN_EXE_lasso-process-delayed-reply-fixture"));
    let mut owner = OwnedService::start(&custodian, spec("sleep", None)).unwrap();
    assert!(owner.status().unwrap_err().to_string().contains("deadline"));
    assert!(owner.status().unwrap_err().to_string().contains("poisoned"));
    assert!(owner.stop().is_err()); // Late status + custodian exit are not teardown proof.
    assert!(owner.stop().is_err()); // Poison persists across idempotent stop calls.
}

#[cfg(target_os = "linux")]
#[test]
fn dirty_marker_survives_custodian_death_and_refuses_portless_relaunch() {
    let _fixture = fixture_scope();
    let path = std::env::temp_dir().join(format!(
        "lasso-dirty-{}-{}.lease",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut s = spec("custodian-crash", None);
    s.lease_path = Some(path.clone());
    if let Ok(mut owner) = OwnedService::start(&custodian(), s) {
        thread::sleep(Duration::from_millis(300));
        assert!(owner.status().is_err());
        assert!(owner.stop().is_err());
    }
    thread::sleep(Duration::from_millis(300)); // Fixture voluntarily self-terminates; no orphan control.
    assert!(!std::fs::read(&path).unwrap().is_empty());
    let mut next = spec("sleep", None);
    next.lease_path = Some(path.clone());
    assert!(OwnedService::start(&custodian(), next)
        .err()
        .unwrap()
        .to_string()
        .contains("dirty"));
    assert!(!std::fs::read(&path).unwrap().is_empty());
    std::fs::remove_file(path).unwrap(); // Owned fixture evidence, service already self-terminated.
}

#[test]
fn health_failure_clears_only_after_confirmed_tree_cleanup() {
    let _fixture = fixture_scope();
    let path = std::env::temp_dir().join(format!(
        "lasso-failed-health-{}-{}.lease",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let port = address();
    let mut s = spec("tree", Some(port));
    s.lease_path = Some(path.clone());
    s.startup_timeout_ms = 100;
    s.health.as_mut().unwrap().expected = b"wrong-health\n".to_vec();
    assert!(OwnedService::start(&custodian(), s).is_err());
    wait_closed(port);
    assert!(std::fs::read(&path).unwrap().is_empty());
    let mut next = spec("sleep", None);
    next.lease_path = Some(path.clone());
    let owner = OwnedService::start(&custodian(), next).unwrap();
    drop(owner);
    assert!(std::fs::read(&path).unwrap().is_empty());
    std::fs::remove_file(path).unwrap();
}

fn fixture_env() -> BTreeMap<String, String> {
    #[cfg(windows)]
    {
        let root =
            std::env::var("SystemRoot").expect("Windows fixture requires explicit SystemRoot");
        BTreeMap::from([("SystemRoot".into(), root)])
    }
    #[cfg(not(windows))]
    {
        BTreeMap::new()
    }
}
#[test]
fn delayed_nested_fixture_reports_sanitized_launch_evidence() {
    let _fixture = fixture_scope();
    let port = address();
    let mut s = spec("tree-delayed", Some(port));
    s.health = None;
    let mut owner = OwnedService::start(&custodian(), s).unwrap();
    thread::sleep(Duration::from_millis(600));
    let state = owner.status().unwrap();
    let ready = lasso_process::probe(
        &TcpHealth {
            address: port,
            expected: b"owned-health\n".to_vec(),
        },
        Duration::from_millis(100),
    );
    owner.stop().unwrap();
    wait_closed(port);
    assert!(
        state.running && ready.is_ok(),
        "owned fixture running={} exit={:?} stdout={} stderr={} health={:?}",
        state.running,
        state.exit_code,
        String::from_utf8_lossy(&state.stdout),
        String::from_utf8_lossy(&state.stderr),
        ready
    );
}

#[test]
fn partial_health_response_obeys_total_deadline() {
    let _fixture = fixture_scope();
    use std::io::Write;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        for _ in 0..100 {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    for _ in 0..16 {
                        if stream.write_all(b"x").is_err() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(15));
                    }
                    return;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(_) => return,
            }
        }
    });
    let began = Instant::now();
    let result = lasso_process::probe(
        &TcpHealth {
            address,
            expected: vec![b'x'; 16],
        },
        Duration::from_millis(50),
    );
    let elapsed = began.elapsed();
    server.join().unwrap();
    assert!(
        result.is_err(),
        "partial progress must not renew health budget"
    );
    assert!(
        elapsed < Duration::from_millis(250),
        "health reporting exceeded total budget: {elapsed:?}"
    );
}

#[test]
fn standalone_probe_enforces_bounds_before_network_io() {
    let _fixture = fixture_scope();
    let mut health = TcpHealth {
        address: "127.0.0.1:9".parse().unwrap(),
        expected: vec![],
    };
    assert!(lasso_process::probe(&health, Duration::from_millis(50)).is_err());
    health.expected = vec![b'x'];
    health.address = "0.0.0.0:9".parse().unwrap();
    assert!(lasso_process::probe(&health, Duration::from_millis(50)).is_err());
    health.address = "127.0.0.1:9".parse().unwrap();
    assert!(lasso_process::probe(&health, Duration::ZERO).is_err());
    assert!(lasso_process::probe(&health, Duration::from_secs(31)).is_err());
}

#[test]
fn valid_health_reply_after_startup_deadline_is_rejected() {
    let _fixture = fixture_scope();
    let port = address();
    let mut launch = spec("health-late", Some(port));
    launch.startup_timeout_ms = 20;
    assert!(
        OwnedService::start(&custodian(), launch).is_err(),
        "late valid identity must not bypass startup budget"
    );
    wait_closed(port);
}

#[path = "custody/output.rs"]
mod output;

#[test]
fn bounded_task_accepts_fast_exit_and_confirms_timeout_cleanup() {
    let _guard = fixture_scope();
    let run = |mode, ms| {
        OwnedService::run_task(&custodian(), spec(mode, None), Duration::from_millis(ms))
    };
    run("task-success", 5000).unwrap();
    assert!(run("exit", 5000).is_err());
    assert!(run("sleep", 200).is_err());
    assert!(run("sleep", 0).is_err());
    run("task-success", 5000).unwrap();
}

#[test]
fn private_task_output_requires_complete_pipes_and_released_tree() {
    let _guard = fixture_scope();
    let root = tempfile::tempdir().unwrap();
    let lease = root.path().join("task-custody");
    let launch = |mode| {
        let mut s = spec(mode, None);
        s.lease_path = Some(lease.clone());
        s
    };
    for _ in 0..8 {
        let out = OwnedService::run_task_output(
            &custodian(),
            launch("task-output"),
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(out.stdout(), b"private-task-output");
        assert_eq!(out.stderr(), b"private-task-diagnostic");
        assert!(std::fs::read(&lease).unwrap().is_empty());
    }
    let mut overflow = launch("task-output-overflow");
    overflow.log_capacity = 64;
    assert!(OwnedService::run_task_output(&custodian(), overflow, Duration::from_secs(5)).is_err());
    assert!(std::fs::read(&lease).unwrap().is_empty());
    assert!(
        OwnedService::run_task_output(&custodian(), launch("exit"), Duration::from_secs(5))
            .is_err()
    );
    assert!(OwnedService::run_task_output(
        &custodian(),
        launch("sleep"),
        Duration::from_millis(200)
    )
    .is_err());
    let port = address();
    let mut tree = launch("task-output-tree");
    tree.args.push(port.to_string());
    let out = OwnedService::run_task_output(&custodian(), tree, Duration::from_secs(5)).unwrap();
    assert!(String::from_utf8_lossy(out.stdout()).contains("parent-output"));
    wait_closed(port);
    assert!(std::fs::read(&lease).unwrap().is_empty());
}

#[test]
fn task_output_rejects_failed_custodian_after_a_success_reply() {
    let _guard = fixture_scope();
    let fault = PathBuf::from(env!(
        "CARGO_BIN_EXE_lasso-process-failed-task-reply-fixture"
    ));
    let result =
        OwnedService::run_task_output(&fault, spec("task-success", None), Duration::from_secs(5));
    assert!(
        matches!(result,Err(error) if error.to_string()=="task custodian did not exit successfully"),
        "failed custodian must release no private bytes"
    );
}

#[test]
fn final_stop_snapshot_has_source_totals_after_real_eof() {
    let _fixture = fixture_scope();
    let mut owner = OwnedService::start(&custodian(), spec("metrics-lines", None)).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let state = owner.status().unwrap();
        if state
            .output
            .as_ref()
            .unwrap()
            .counts
            .as_ref()
            .unwrap()
            .stdout
            .lines
            == 1002
        {
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(10));
    }
    let state = owner.stop_snapshot().unwrap();
    let window = state.output.unwrap();
    assert!(window.dropped > 0);
    let counts = window.counts.unwrap();
    assert_eq!(counts.stdout.lines, 1003);
    assert_eq!(counts.stderr.lines, 2);
    assert_eq!(counts.stdout.records, 1005);
    assert_eq!(counts.stderr.records, 4);
    assert!(counts.stdout.eof && counts.stdout.complete);
    assert!(counts.stderr.eof && counts.stderr.complete);
    assert!(!state.running);
    assert!(owner.stop_snapshot().is_err());
    owner.stop().unwrap();
}

#[test]
fn final_stop_witness_distinguishes_observed_natural_exits() {
    use lasso_process::StopWitness;
    let _fixture = fixture_scope();
    for (code, expected) in [
        ("0", StopWitness::Exited),
        ("1", StopWitness::Crashed),
        ("7", StopWitness::Crashed),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut config = spec("metrics-controlled", None);
        config.cwd = root.path().to_owned();
        let mut owner = OwnedService::start(&custodian(), config).unwrap();
        let pending = root.path().join("end-run.pending");
        std::fs::write(&pending, code).unwrap();
        std::fs::rename(pending, root.path().join("end-run")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while owner.status().unwrap().running {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let final_state = owner.stop_snapshot().unwrap();
        assert_eq!(final_state.stop_witness, Some(expected));
        let mut legacy = serde_json::to_value(final_state).unwrap();
        legacy.as_object_mut().unwrap().remove("stop_witness");
        assert_eq!(
            serde_json::from_value::<lasso_process::Snapshot>(legacy)
                .unwrap()
                .stop_witness,
            None
        );
    }
}

#[test]
fn final_stop_witness_records_confirmed_owned_dispatch() {
    use lasso_process::StopWitness;
    let _fixture = fixture_scope();
    let mut owner = OwnedService::start(&custodian(), spec("sleep", None)).unwrap();
    let final_state = owner.stop_snapshot().unwrap();
    #[cfg(unix)]
    assert_eq!(final_state.stop_witness, Some(StopWitness::Stopped));
    #[cfg(windows)]
    assert_eq!(final_state.stop_witness, Some(StopWitness::Stopped));
}
