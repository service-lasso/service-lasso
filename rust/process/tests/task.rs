//! Real finite-task completion, asynchronous cancellation and custody closure.
use lasso_process::{
    task::{Completion, OwnedTask, TaskFailure, TaskState},
    LaunchSpec,
};
use std::{
    collections::BTreeMap,
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
fn custodian() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lasso-process-custodian"))
}
fn spec(mode: &str) -> LaunchSpec {
    #[allow(unused_mut)]
    let mut env = BTreeMap::new();
    #[cfg(windows)]
    env.insert("SystemRoot".into(), std::env::var("SystemRoot").unwrap());
    LaunchSpec {
        program: PathBuf::from(env!("CARGO_BIN_EXE_lasso-process-fixture")),
        lease_path: None,
        args: vec![mode.into()],
        cwd: std::env::current_dir().unwrap(),
        env,
        ports: vec![],
        health: None,
        log_capacity: 1024,
        startup_timeout_ms: 1500,
    }
}
fn terminal(owner: &mut OwnedTask) -> Result<lasso_process::task::TerminalOutcome, TaskFailure> {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        match owner.poll()? {
            TaskState::Terminal(v) => return Ok(v),
            TaskState::Running => {
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}
fn wait_port(port: SocketAddr, open: bool) {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        if TcpStream::connect_timeout(&port, Duration::from_millis(40)).is_ok() == open {
            return;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn real_terminal_exit_timeout_and_private_output() {
    for (mode, code) in [("task-output", 0), ("exit", 7)] {
        let mut task = OwnedTask::start(&custodian(), spec(mode), Duration::from_secs(5)).unwrap();
        let out = terminal(&mut task).unwrap();
        assert_eq!(out.completion(), Completion::Exited);
        assert_eq!(out.exit_code(), Some(code));
        assert!(out.pid().is_some());
        assert!(out.output_complete());
        if code == 0 {
            assert_eq!(out.stdout(), b"private-task-output");
            assert_eq!(out.stderr(), b"private-task-diagnostic");
        }
        assert!(task.poll().is_err());
    }
    let mut task =
        OwnedTask::start(&custodian(), spec("sleep"), Duration::from_millis(200)).unwrap();
    let out = terminal(&mut task).unwrap();
    assert_eq!(out.completion(), Completion::TimedOut);
    assert_eq!(out.exit_code(), None);
    assert!(out.output_complete());
    assert!(OwnedTask::start(&custodian(), spec("sleep"), Duration::ZERO).is_err());
    assert!(OwnedTask::start(&custodian(), spec("sleep"), Duration::from_secs(301)).is_err());
    assert!(
        OwnedTask::start(Path::new("relative"), spec("sleep"), Duration::from_secs(5)).is_err()
    );
}
#[test]
fn cancellation_and_drop_are_nonblocking_and_remove_real_descendants() {
    for cancel in [true, false] {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let mut launch = spec("task-owned-tree");
        launch.args.push(port.to_string());
        let mut task = OwnedTask::start(&custodian(), launch, Duration::from_secs(30)).unwrap();
        wait_port(port, true);
        let now = Instant::now();
        assert!(matches!(task.poll().unwrap(), TaskState::Running));
        if cancel {
            task.request_cancel();
            task.request_cancel();
            assert!(now.elapsed() < Duration::from_millis(500));
            let out = terminal(&mut task).unwrap();
            assert_eq!(out.completion(), Completion::Cancelled);
            assert!(out.output_complete());
        }
        drop(task);
        wait_port(port, false);
    }
}
#[test]
fn failed_custodian_never_releases_terminal_output() {
    let fault = PathBuf::from(env!(
        "CARGO_BIN_EXE_lasso-process-failed-task-reply-fixture"
    ));
    let mut task = OwnedTask::start(&fault, spec("task-success"), Duration::from_secs(5)).unwrap();
    assert!(matches!(
        terminal(&mut task),
        Err(TaskFailure::CleanupAmbiguous)
    ));
}
#[cfg(unix)]
#[test]
fn signal_exit_never_fabricates_a_numeric_exit_code() {
    let mut task =
        OwnedTask::start(&custodian(), spec("task-signal"), Duration::from_secs(5)).unwrap();
    let out = terminal(&mut task).unwrap();
    assert_eq!(out.completion(), Completion::Exited);
    assert_eq!(out.exit_code(), None);
    assert!(out.output_complete());
}

#[test]
fn terminal_timing_is_recorded_before_late_actor_poll() {
    let began = Instant::now();
    let mut task =
        OwnedTask::start(&custodian(), spec("sleep"), Duration::from_millis(200)).unwrap();
    thread::sleep(Duration::from_millis(1100));
    let out = terminal(&mut task).unwrap();
    let timing = out.timing();
    assert_eq!(out.completion(), Completion::TimedOut);
    assert!(timing.elapsed_ms >= 150);
    assert!(u128::from(timing.elapsed_ms) + 250 < began.elapsed().as_millis());
    assert!(timing.began_at_ms.is_some() && timing.finished_at_ms.is_some());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    assert!(u128::from(timing.finished_at_ms.unwrap()) + 250 < now);
}

#[test]
fn inconsistent_successful_custodian_cannot_release_output() {
    let fault = PathBuf::from(env!(
        "CARGO_BIN_EXE_lasso-process-failed-task-reply-fixture"
    ));
    for mode in ["wrong-pid", "still-running", "wrong-code", "stop-running"] {
        let mut task = OwnedTask::start(&fault, spec(mode), Duration::from_secs(1)).unwrap();
        assert!(
            matches!(terminal(&mut task), Err(TaskFailure::ProtocolAmbiguous)),
            "{mode}"
        );
    }
}
#[test]
fn overflow_cannot_claim_complete_private_output() {
    let mut task = OwnedTask::start(
        &custodian(),
        spec("task-output-overflow"),
        Duration::from_secs(5),
    )
    .unwrap();
    let out = terminal(&mut task).unwrap();
    assert_eq!(out.completion(), Completion::Exited);
    assert_eq!(out.stdout().len(), 1024);
    assert_eq!(out.stdout_dropped(), 8192 - 1024);
    assert!(!out.output_complete());
}

#[test]
fn cancellation_while_custodian_is_busy_preserves_observed_outcome() {
    let fault = PathBuf::from(env!(
        "CARGO_BIN_EXE_lasso-process-failed-task-reply-fixture"
    ));
    for (mode, expected) in [
        ("pause-launch", Completion::Cancelled),
        ("pause-finish", Completion::Exited),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut launch = spec(mode);
        launch.cwd = root.path().to_owned();
        launch.startup_timeout_ms = 5000;
        let mut task = OwnedTask::start(&fault, launch, Duration::from_secs(8)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !root.path().join("paused").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        task.request_cancel();
        assert!(matches!(task.poll().unwrap(), TaskState::Running));
        assert!(start.elapsed() < Duration::from_millis(500));
        std::fs::write(root.path().join("resume"), []).unwrap();
        assert_eq!(terminal(&mut task).unwrap().completion(), expected);
    }
}
