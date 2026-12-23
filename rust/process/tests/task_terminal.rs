#![cfg(target_os = "linux")]
//! A PTY EOF is not confirmation of the one-shot task's two capture pipes.
use lasso_process::{read_frame, write_frame, LaunchSpec, Reply, Request};
use std::{
    io::BufReader,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
struct Owner(Child);
impl Drop for Owner {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
#[test]
fn exited_terminal_cannot_release_a_pipe_task_snapshot() {
    let mut owner = Owner(
        Command::new(env!("CARGO_BIN_EXE_lasso-process-custodian"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut input = owner.0.stdin.take().unwrap();
    let mut output = BufReader::new(owner.0.stdout.take().unwrap());
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || loop {
        let result = read_frame(&mut output).and_then(|bytes| {
            serde_json::from_slice::<Reply>(&bytes).map_err(std::io::Error::other)
        });
        let ended = result.is_err();
        if tx.send(result.map_err(|_| ())).is_err() || ended {
            break;
        }
    });
    let spec = LaunchSpec {
        program: env!("CARGO_BIN_EXE_lasso-process-fixture").into(),
        lease_path: None,
        args: vec!["task-success".into()],
        cwd: std::env::current_dir().unwrap(),
        env: Default::default(),
        ports: vec![],
        health: None,
        log_capacity: 1024,
        startup_timeout_ms: 3000,
    };
    let request = |message, input: &mut std::process::ChildStdin| {
        write_frame(input, &message).unwrap();
        rx.recv_timeout(Duration::from_secs(4))
            .unwrap()
            .unwrap()
            .snapshot
            .unwrap()
    };
    request(Request::LaunchTerminal(Box::new(spec), 24, 80), &mut input);
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        if !request(Request::Status, &mut input).running {
            break;
        }
        assert!(Instant::now() < deadline, "terminal leader exit deadline");
        thread::sleep(Duration::from_millis(10));
    }
    write_frame(&mut input, &Request::FinishTask).unwrap();
    // The custodian must fail closed without releasing an empty success snapshot.
    if let Ok(reply) = rx.recv_timeout(Duration::from_secs(4)).unwrap() {
        assert!(reply.snapshot.is_none() && reply.error.is_some());
    }
    while owner.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "custodian exit deadline");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!owner.0.wait().unwrap().success());
    reader.join().unwrap();
}
