//! Adversarial private-channel fixture only. Launches no service processes.
use lasso_process::{read_frame, write_frame, Reply, Snapshot};
use std::{
    io::{self, BufReader},
    thread,
    time::Duration,
};
fn main() {
    let stdin = io::stdin();
    let mut input = BufReader::new(stdin.lock());
    let stdout = io::stdout();
    let mut output = stdout.lock();
    for index in 0..3 {
        if read_frame(&mut input).is_err() {
            return;
        }
        if index == 2 {
            thread::sleep(Duration::from_millis(5200));
        }
        let _ = write_frame(
            &mut output,
            &Reply {
                snapshot: Some(Snapshot {
                    stop_witness: None,
                    direct: None,
                    output: None,
                    pid: std::process::id(),
                    running: true,
                    exit_code: None,
                    stdout: vec![],
                    stderr: vec![],
                    stdout_dropped: 0,
                    stderr_dropped: 0,
                }),
                error: None,
            },
        );
    }
    let _ = read_frame(&mut input);
}
