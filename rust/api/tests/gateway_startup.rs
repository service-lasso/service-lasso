//! SPEC-2383 L2383-3: actual owner startup and teardown, no policy substitution.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const ADMIN: &str = "isolated-startup-owner-00000000000000000";
const OBSERVER: &str = "isolated-startup-reader-0000000000000000";
fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-gateway")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
struct Owner {
    child: std::process::Child,
    root: Option<tempfile::TempDir>,
}
impl Owner {
    fn wait(&mut self) -> bool {
        let until = Instant::now() + Duration::from_secs(12);
        while Instant::now() < until {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.success();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        if !self.wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(root) = self.root.take() {
                eprintln!("unconfirmed teardown retained {:?}", root.keep());
            }
        }
    }
}
fn launch(skip: bool) -> (Owner, String) {
    let root = tempfile::tempdir().unwrap();
    let services = root.path().join("services");
    fs::create_dir_all(services.join("demo")).unwrap();
    fs::write(services.join("demo/service.json"),json!({"id":"demo","name":"Demo","autostart":true,"executable":tool("fixture"),"args":["sleep"]}).to_string()).unwrap();
    let workspace = root.path().join("workspace");
    drop(lasso_state::create_private_workspace(&workspace).unwrap());
    let mut runtime =
        lasso_native::runtime::Runtime::open(&workspace, &services, &tool("custodian")).unwrap();
    runtime
        .apply_runtime(
            runtime.revision(),
            lasso_native::runtime::RuntimeAction::SetAutostart(true),
            &[],
        )
        .unwrap();
    runtime.shutdown().unwrap();
    drop(runtime);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    cmd.env_clear()
        .env("PATH", "")
        .env("SERVICE_LASSO_API_TOKEN", ADMIN)
        .env("LASSO_OBSERVER_TOKEN", OBSERVER);
    #[cfg(windows)]
    cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    cmd.arg(workspace)
        .arg(services)
        .arg(tool("custodian"))
        .arg(env!("CARGO_BIN_EXE_lasso-api"));
    if skip {
        cmd.arg("--noautostart");
    }
    let child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut owner = Owner {
        child,
        root: Some(root),
    };
    let output = owner.child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { return };
            let _ = tx.send(line);
        }
    });
    let ready: Value =
        serde_json::from_str(&rx.recv_timeout(Duration::from_secs(15)).unwrap()).unwrap();
    let host = ready["api"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap()
        .to_string();
    (owner, host)
}
fn running(host: &str) -> u64 {
    let mut stream = TcpStream::connect(host).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(stream,"GET /api/dashboard HTTP/1.1\r\nHost: {host}\r\nx-service-lasso-admin-token: {ADMIN}\r\nConnection: close\r\n\r\n").unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    assert!(raw.starts_with("HTTP/1.1 200"));
    let body = raw.split_once("\r\n\r\n").unwrap().1;
    serde_json::from_str::<Value>(body).unwrap()["summary"]["servicesRunning"]
        .as_u64()
        .unwrap()
}
#[test]
fn startup_opt_out_is_launch_local_and_eof_closes_actual_owner() {
    for (skip, expected) in [(false, 1), (true, 0)] {
        let (mut owner, host) = launch(skip);
        assert_eq!(running(&host), expected);
        owner
            .child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(b"interactive input\n")
            .unwrap();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(running(&host), expected);
        drop(owner.child.stdin.take());
        assert!(owner.wait());
        assert!(TcpStream::connect(&host).is_err());
        let workspace = owner.root.as_ref().unwrap().path().join("workspace");
        let state = lasso_state::Workspace::open(&workspace).unwrap();
        assert_eq!(
            state.read("runtime-startup-v1").unwrap().unwrap()["enabled"],
            true
        );
    }
}
#[cfg(unix)]
#[test]
fn terminate_and_interrupt_complete_owned_teardown() {
    for signal in [libc::SIGTERM, libc::SIGINT] {
        let (mut owner, host) = launch(false);
        assert_eq!(running(&host), 1);
        assert_eq!(unsafe { libc::kill(owner.child.id() as i32, signal) }, 0);
        assert!(owner.wait());
        assert!(TcpStream::connect(&host).is_err());
    }
}
