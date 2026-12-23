//! Controlled fault: valid-looking private replies followed by a failed custodian exit.
use lasso_process::{read_frame, write_frame, Reply, Request, Snapshot};
use std::io::{self, BufReader};
fn main() {
    let mut input = BufReader::new(io::stdin().lock());
    let mut output = io::stdout().lock();
    loop {
        let frame = read_frame(&mut input).unwrap();
        let request: Request = serde_json::from_slice(&frame).unwrap();
        let finish = matches!(request, Request::FinishTask);
        assert!(matches!(
            request,
            Request::Launch(_) | Request::Status | Request::FinishTask
        ));
        let snapshot = Snapshot {
            output: None,
            pid: std::process::id(),
            running: false,
            exit_code: Some(0),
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
            std::process::exit(7)
        }
    }
}
