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
    launch_options(skip, &[])
}
fn spawn_owner(skip: bool, extra: &[String], stalled: Option<(u16, bool)>) -> Owner {
    let root = tempfile::tempdir().unwrap();
    let services = root.path().join("services");
    fs::create_dir_all(services.join("demo")).unwrap();
    let mut manifest = json!({"id":"demo","name":"Demo","autostart":true,"executable":tool("fixture"),"args":["sleep"]});
    if let Some((port, _)) = stalled {
        manifest["args"] = json!([
            "stall-http",
            port.to_string(),
            root.path().join("requested")
        ]);
        manifest["ports"] = json!({"service":port});
        manifest["healthchecks"] = json!([{"type":"http","url":"http://127.0.0.1:${SERVICE_PORT}/health","timeout":5000,"start_period":350,"interval":4000,"retries":2}]);
    }
    fs::write(services.join("demo/service.json"), manifest.to_string()).unwrap();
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
    {
        use std::os::windows::process::CommandExt;
        cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
        cmd.creation_flags(0x00000200);
    }
    let custodian = tool("custodian");
    #[cfg(target_os = "linux")]
    let custodian = if matches!(stalled, Some((_, true))) {
        use std::os::unix::fs::PermissionsExt;
        // Forward every byte to the real custodian, but fail its final exit.
        let wrapper = root.path().join("nonzero-custodian");
        fs::copy(&custodian, wrapper.with_extension("real")).unwrap();
        fs::write(&wrapper, b"#!/bin/sh\n\"$0.real\" \"$@\"\nexit 79\n").unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
        wrapper
    } else {
        custodian
    };
    cmd.arg(workspace)
        .arg(services)
        .arg(custodian)
        .arg(env!("CARGO_BIN_EXE_lasso-api"));
    if skip {
        cmd.arg("--noautostart");
    }
    cmd.args(extra);
    let child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    Owner {
        child,
        root: Some(root),
    }
}

fn launch_options(skip: bool, extra: &[String]) -> (Owner, String) {
    let mut owner = spawn_owner(skip, extra, None);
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

fn shutdown_body(owner: &Owner) -> Value {
    let record =
        lasso_state::read_native_instance(&owner.root.as_ref().unwrap().path().join("workspace"))
            .unwrap()
            .unwrap();
    json!({"confirm":true,"instanceId":record.instance_id,"workspaceId":record.workspace_id,"servicesId":record.services_id})
}
fn post_shutdown(host: &str, token: &str, body: &Value) -> Option<u16> {
    let mut socket = TcpStream::connect(host).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    let body = body.to_string();
    write!(socket,"POST /api/runtime/actions/shutdown HTTP/1.1\r\nHost: {host}\r\nx-service-lasso-admin-token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).ok()?;
    let mut raw = String::new();
    socket.read_to_string(&mut raw).ok()?;
    raw.split_whitespace().nth(1)?.parse().ok()
}
#[test]
fn shutdown_binds_instance_and_serializes_concurrent_admission() {
    let (mut owner, host) = launch(false);
    let body = shutdown_body(&owner);
    let workspace = owner.root.as_ref().unwrap().path().join("workspace");
    assert!(!lasso_state::native_lease_available(&workspace).unwrap());
    assert_eq!(post_shutdown(&host, "unknown", &body), Some(401));
    assert_eq!(post_shutdown(&host, OBSERVER, &body), Some(403));
    for bad in [
        json!({"confirm":true}),
        json!({"confirm":false,"instanceId":body["instanceId"],"workspaceId":body["workspaceId"],"servicesId":body["servicesId"]}),
        json!({"confirm":true,"instanceId":"native-owner-00000000000000000000000000000000","workspaceId":body["workspaceId"],"servicesId":body["servicesId"]}),
    ] {
        assert_eq!(post_shutdown(&host, ADMIN, &bad), Some(409));
        assert_eq!(running(&host), 1);
    }
    let gate = std::sync::Arc::new(std::sync::Barrier::new(3));
    let requests: Vec<_> = (0..2)
        .map(|_| {
            let gate = gate.clone();
            let host = host.clone();
            let body = body.clone();
            std::thread::spawn(move || {
                gate.wait();
                post_shutdown(&host, ADMIN, &body)
            })
        })
        .collect();
    gate.wait();
    let statuses: Vec<_> = requests.into_iter().map(|r| r.join().unwrap()).collect();
    assert_eq!(
        statuses.iter().filter(|s| **s == Some(202)).count(),
        1,
        "{statuses:?}"
    );
    assert!(owner.wait());
    assert!(lasso_state::native_lease_available(&workspace).unwrap());
    let state = lasso_state::Workspace::open(&workspace).unwrap();
    let ledger = state.read("runtime-control-v1").unwrap().unwrap();
    assert_eq!(ledger["rows"].as_array().unwrap().len(), 1);
    assert_eq!(ledger["rows"][0]["instanceId"], body["instanceId"]);
}
#[test]
fn reused_port_rejects_previous_instance_and_releases_both_leases() {
    let (mut first, host) = launch(false);
    let old = shutdown_body(&first);
    let workspace = first.root.as_ref().unwrap().path().join("workspace");
    drop(first.child.stdin.take());
    assert!(first.wait());
    assert!(lasso_state::native_lease_available(&workspace).unwrap());
    let port = host.rsplit_once(':').unwrap().1.to_string();
    let (mut second, reused) = launch_options(
        false,
        &[
            "--port".into(),
            port,
            "--port-policy".into(),
            "fixed".into(),
        ],
    );
    assert_eq!(reused, host);
    assert_eq!(post_shutdown(&reused, ADMIN, &old), Some(409));
    assert_eq!(running(&reused), 1);
    assert_eq!(
        post_shutdown(&reused, ADMIN, &shutdown_body(&second)),
        Some(202)
    );
    assert!(second.wait());
}

#[cfg(windows)]
#[test]
fn console_break_reaches_owner_without_killing_private_children() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    }
    let (mut owner, host) = launch(false);
    assert_eq!(running(&host), 1);
    assert_ne!(unsafe { GenerateConsoleCtrlEvent(1, owner.child.id()) }, 0);
    assert!(
        owner.wait(),
        "console break must confirm private Stop and capture EOF"
    );
    assert!(TcpStream::connect(&host).is_err());
    let workspace = owner.root.as_ref().unwrap().path().join("workspace");
    assert!(lasso_state::native_lease_available(&workspace).unwrap());
    let _state = lasso_state::Workspace::open(&workspace).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn stop_during_autostart_never_announces_ready() {
    for (terminate, fail_stop) in [(false, false), (true, false), (false, true)] {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut owner = spawn_owner(false, &[], Some((port, fail_stop)));
        let root = owner.root.as_ref().unwrap().path().to_owned();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !root.join("requested").is_file() {
            assert!(owner.child.try_wait().unwrap().is_none() && Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let start = Instant::now();
        if terminate {
            assert_eq!(
                unsafe { libc::kill(owner.child.id() as i32, libc::SIGTERM) },
                0
            );
        } else {
            drop(owner.child.stdin.take());
        }
        let stopped = owner.wait();
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(2500),
            "startup stop took {elapsed:?}"
        );
        assert_eq!(stopped, !fail_stop);
        let mut output = String::new();
        owner
            .child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut output)
            .unwrap();
        assert!(output.trim().is_empty(), "unexpected pre-ready output");
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        let state = lasso_state::Workspace::open(root.join("workspace")).unwrap();
        assert_eq!(
            state.read("runtime-startup-v1").unwrap().unwrap()["enabled"],
            true
        );
        let life = state.read("lifecycle-v1").unwrap().unwrap();
        if fail_stop {
            assert_ne!(life["phase"], "stopped");
            assert!(life["owners"]["demo"].is_u64());
            drop(state);
            drop(owner.root.take()); // Deliberate failed exit, actual port and lease released.
            continue;
        }
        assert_eq!(life["desired"], json!([]));
        assert_eq!(life["owners"], json!({}));
        assert_eq!(life["phase"], "stopped");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn interrupted_desired_recovery_stops_before_ready() {
    use std::os::unix::fs::PermissionsExt;
    for terminate in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        let services = root.path().join("services");
        let flag = root.path().join("stall");
        let marker = root.path().join("requested");
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let script = root.path().join("generated-service");
        fs::write(
            &script,
            br#"#!/bin/sh
if [ -f "$1" ]; then
    exec "$2" stall-http "$3" "$4"
fi
exec "$2" diagnostic-http "$3" "$1"
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir_all(services.join("demo")).unwrap();
        fs::write(
            services.join("demo/service.json"),
            json!({
                "id":"demo","name":"Demo","autostart":true,"executable":script,
                "args":[flag,tool("fixture"),port.to_string(),marker],
                "ports":{"service":port},
                "healthchecks":[{"type":"http","url":"http://127.0.0.1:${SERVICE_PORT}/health",
                "timeout":5000,"start_period":350,"interval":4000,"retries":2}]
            })
            .to_string(),
        )
        .unwrap();
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let mut rt =
            lasso_native::runtime::Runtime::open(&workspace, &services, &tool("custodian"))
                .unwrap();
        rt.apply_runtime(
            rt.revision(),
            lasso_native::runtime::RuntimeAction::SetAutostart(true),
            &[],
        )
        .unwrap();
        rt.shutdown().unwrap();
        drop(rt);
        let launch = |recover: bool| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
            cmd.env_clear()
                .env("PATH", "")
                .env("SERVICE_LASSO_API_TOKEN", ADMIN)
                .env("LASSO_OBSERVER_TOKEN", OBSERVER)
                .arg(&workspace)
                .arg(&services)
                .arg(tool("custodian"))
                .arg(env!("CARGO_BIN_EXE_lasso-api"));
            cmd.env(
                "LASSO_SUPERVISED_HTTP",
                if recover { "resume-v1" } else { "start-v1" },
            );
            if recover {
                cmd.arg("--noautostart");
            }
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let input = child.stdin.as_mut().unwrap();
            if recover {
                input.write_all(&[2; 32]).unwrap();
            }
            input.write_all(&[1; 32]).unwrap();
            Owner { child, root: None }
        };
        let ready = |owner: &mut Owner| {
            let output = owner.child.stdout.take().unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(BufReader::new(output).lines().next().unwrap().unwrap());
            });
            let value: Value =
                serde_json::from_str(&rx.recv_timeout(Duration::from_secs(12)).unwrap()).unwrap();
            assert_eq!(value["event"], "ready");
            assert_eq!(
                running(
                    value["api"]
                        .as_str()
                        .unwrap()
                        .strip_prefix("http://")
                        .unwrap()
                ),
                1
            );
        };
        let mut first = launch(false);
        ready(&mut first);
        first.child.kill().unwrap();
        first.child.wait().unwrap();
        let until = Instant::now() + Duration::from_secs(8);
        while TcpStream::connect(("127.0.0.1", port)).is_ok() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        fs::write(&flag, b"stall").unwrap();
        let mut recovering = launch(true);
        let until = Instant::now() + Duration::from_secs(12);
        while !marker.is_file() {
            assert!(
                recovering.child.try_wait().unwrap().is_none() && Instant::now() < until,
                "missing recovery probe"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let started = Instant::now();
        if terminate {
            assert_eq!(
                unsafe { libc::kill(recovering.child.id() as i32, libc::SIGTERM) },
                0
            );
        } else {
            drop(recovering.child.stdin.take());
        }
        let stopped = recovering.wait();
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(2500),
            "recovery stop took {elapsed:?}"
        );
        assert!(stopped);
        let mut text = String::new();
        recovering
            .child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(text.trim().is_empty());
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        let state = lasso_state::Workspace::open(&workspace).unwrap();
        let life = state.read("lifecycle-v1").unwrap().unwrap();
        assert_eq!(life["owners"], json!({}));
        assert_eq!(life["desired"], json!([]));
        assert_eq!(life["phase"], "stopped");
        assert_eq!(
            state.read("runtime-startup-v1").unwrap().unwrap()["enabled"],
            true
        );
        drop(state);
        fs::remove_file(&flag).unwrap();
        let mut restored = launch(false);
        ready(&mut restored);
        drop(restored.child.stdin.take());
        assert!(restored.wait());
    }
}
