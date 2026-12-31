//! Controlled custody protocol failures and deterministic cancellation barriers.
use lasso_process::{read_frame, write_frame, Reply, Request, Snapshot};
use std::io::{self, BufReader};
fn main() {
    let mut input = BufReader::new(io::stdin().lock());
    let mut output = io::stdout().lock();
    let mut mode = String::new();
    let mut barrier = None;
    loop {
        let frame = read_frame(&mut input).unwrap();
        let request: Request = serde_json::from_slice(&frame).unwrap();
        if let Request::Launch(spec) = &request {
            mode = spec.args[0].clone();
            if matches!(mode.as_str(), "pause-launch" | "pause-finish") {
                barrier = Some(spec.cwd.clone());
            }
        }
        let finish = matches!(request, Request::FinishTask | Request::Stop);
        if (mode == "pause-launch" && matches!(request, Request::Launch(_)))
            || (mode == "pause-finish" && finish)
        {
            let root = barrier.as_ref().unwrap();
            std::fs::File::create_new(root.join("paused")).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
            while !root.join("resume").exists() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let stopping = mode == "stop-running" || mode == "pause-launch";
        assert!(matches!(
            request,
            Request::Launch(_) | Request::Status | Request::FinishTask | Request::Stop
        ));
        let snapshot = Snapshot {
            stop_witness: None,
            direct: None,
            output: None,
            pid: std::process::id() + u32::from(finish && mode == "wrong-pid"),
            running: (stopping && (!finish || mode == "stop-running"))
                || (finish && mode == "still-running"),
            exit_code: (!stopping).then_some(i32::from(finish && mode == "wrong-code")),
            stdout: b"private-unreleased-output".to_vec(),
            stderr: Vec::new(),
            stdout_dropped: 0,
            stderr_dropped: 0,
        };
        write_frame(
            &mut output,
            &Reply {
                snapshot: Some(snapshot),
                error: None,
            },
        )
        .unwrap();
        if finish {
            std::process::exit(if mode == "task-success" { 7 } else { 0 })
        }
    }
}
