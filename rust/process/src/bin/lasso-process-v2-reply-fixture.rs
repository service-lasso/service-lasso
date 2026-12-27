//! Controlled private-channel refusal shapes. No service is launched.
#[cfg(target_os = "linux")]
mod fixture {
    use lasso_process::{read_frame, write_frame, Request, Snapshot};
    use serde_json::json;
    use std::{
        io::{self, BufReader, Write},
        path::PathBuf,
    };
    fn snapshot(running: bool) -> Snapshot {
        Snapshot {
            direct: None,
            terminal: None,
            output: None,
            pid: std::process::id(),
            running,
            exit_code: if running { None } else { Some(0) },
            stdout: vec![],
            stderr: vec![],
            stdout_dropped: 0,
            stderr_dropped: 0,
        }
    }
    pub fn run() {
        let mut input = BufReader::new(io::stdin().lock());
        let mut output = io::stdout().lock();
        let mut root = PathBuf::new();
        let mut mode = String::new();
        while let Ok(frame) = read_frame(&mut input) {
            let request: Request = serde_json::from_slice(&frame).unwrap();
            #[cfg(target_os = "linux")]
            if let Request::LaunchTerminal(spec, _, _) = &request {
                root = spec.cwd.clone();
                mode = spec.args[0].clone();
            }
            #[cfg(target_os = "linux")]
            if matches!(request, Request::InputV2(_) | Request::Input(_)) {
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(root.join("v2-requests"))
                    .unwrap();
                writeln!(file, "input").unwrap();
                file.sync_all().unwrap();
                let reply = match mode.as_str() {
                    "contradictory" => {
                        json!({"snapshot":snapshot(true),"error":"terminal_v2_input_incomplete"})
                    }
                    "unknown" => {
                        json!({"snapshot":null,"error":"terminal_v2_input_incomplete","extra":true})
                    }
                    "missing" => json!({"error":"terminal_v2_input_incomplete"}),
                    "other" => json!({"snapshot":null,"error":"other_refusal"}),
                    _ => json!({"snapshot":null,"error":"terminal_v2_input_incomplete"}),
                };
                write_frame(&mut output, &reply).unwrap();
                continue;
            }
            let stop = matches!(request, Request::Stop);
            let mut value = json!(snapshot(!stop));
            if matches!(request, Request::Screen) {
                value["stdout"] = json!(b"private-rejected-v2-frame".to_vec());
                match mode.as_str() {
                    "v2-size" => {
                        value["terminal"] = json!({"rows":0,"cols":80,"ageMs":10,"idleMs":0})
                    }
                    "v2-time" => {
                        value["terminal"] = json!({"rows":24,"cols":80,"ageMs":10,"idleMs":11})
                    }
                    "v2-field" => value["terminal"] = json!({"rows":24,"cols":80,"ageMs":10}),
                    _ => (),
                }
            }
            write_frame(&mut output, &json!({"snapshot":value,"error":null})).unwrap();
            if stop {
                return;
            }
        }
    }
}
fn main() {
    #[cfg(target_os = "linux")]
    fixture::run();
}
