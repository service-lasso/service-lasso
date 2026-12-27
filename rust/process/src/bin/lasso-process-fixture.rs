//! Owned disposable acceptance fixture; never selects workspace services.
use lasso_process::{LaunchSpec, OwnedService};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
fn sleep() {
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}
#[allow(clippy::zombie_processes)] // Deliberate owned-tree/orphan fixtures; custodian reaps.
fn main() {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("command-receipt") => {
            let read = |key: &str| std::env::var(format!("SERVICE_LASSO_{key}")).unwrap();
            let value = |key: &str| serde_json::from_str::<serde_json::Value>(&read(key)).unwrap();
            assert_eq!(read("RUN_SOURCE"), "manual");
            assert_eq!(read("ACTION_ID"), read("TARGET_ACTION_ID"));
            assert_eq!(value("ACTION_PARAMS")["slot"], 1);
            assert_eq!(value("ACTION_PAYLOAD")["slot"], 2);
            assert_eq!(
                value("ACTION_INLINE_METADATA"),
                serde_json::json!({"slot":2})
            );
            if read("ACTION_PAYLOAD_SOURCE") == "mixed" {
                assert_eq!(value("ACTION_PAYLOAD")["base"], true);
                assert_eq!(read("ACTION_PAYLOAD_REF"), "sample");
            }
            let mut proof = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("data/effects")
                .unwrap();
            proof.write_all(b"effect\n").unwrap();
            proof.sync_all().unwrap();
            println!("PRIVATE_COMMAND_STDOUT");
            eprintln!("PRIVATE_COMMAND_STDERR");
            if args.get(2).is_some_and(|s| s == "wait") {
                sleep();
            }
        }
        Some("workflow-tree") => {
            let port = args[2].parse::<u16>().unwrap();
            Command::new(std::env::current_exe().unwrap())
                .arg("leaf")
                .arg(format!("127.0.0.1:{port}"))
                .stdin(Stdio::null())
                .spawn()
                .unwrap();
            sleep();
        }
        Some("direct-read") => loop {
            if let Some(gate) = args.get(3) {
                while std::path::Path::new(gate).exists() {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            let mut line = String::new();
            let bytes = std::io::stdin().read_line(&mut line).unwrap();
            if bytes == 0 {
                break;
            }
            assert!(line.ends_with('\n'));
            if let Some(marker) = args.get(2) {
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(marker)
                    .unwrap();
                writeln!(file, "{bytes}").unwrap();
            }
            println!("length={bytes}");
        },
        Some("direct-idle") => sleep(),
        #[cfg(target_os = "linux")]
        Some("direct-close") => {
            unsafe {
                libc::close(0);
            }
            println!("closed");
            sleep();
        }

        Some("tree" | "tree-delayed") => {
            if args[1] == "tree-delayed" {
                thread::sleep(Duration::from_millis(250));
            }
            let child = Command::new(std::env::current_exe().unwrap())
                .arg("leaf")
                .arg(&args[2])
                .stdin(Stdio::null())
                .spawn()
                .unwrap();
            println!("child:{}", child.id());
            sleep();
        }
        Some("udp-health") => {
            let port = args[2].parse::<u16>().unwrap();
            let listener = std::net::UdpSocket::bind(("127.0.0.1", port)).unwrap();
            let mut buf = [0; 64];
            let mut first = true;
            loop {
                let (n, peer) = listener.recv_from(&mut buf).unwrap();
                if &buf[..n] != b"ping" || !peer.ip().is_loopback() {
                    continue;
                }
                let answer = match args[3].as_str() {
                    "silent" => continue,
                    "wrong" => b"no".as_slice(),
                    "retry" if first => b"no",
                    "long" => &[b'x'; 1025],
                    "match" | "retry" => b"pong",
                    _ => panic!("unexpected fixture mode"),
                };
                first = false;
                listener.send_to(answer, peer).unwrap();
            }
        }
        Some("diagnostic-http" | "delayed-http" | "exit-http" | "trickle-http" | "stall-http") => {
            let mut delayed = args[1] == "delayed-http";
            let port = args[2].parse::<u16>().unwrap();
            let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut buf = [0; 4096];
                if stream
                    .read(&mut buf)
                    .is_ok_and(|n| buf[..n].starts_with(b"GET /health "))
                {
                    if matches!(
                        args[1].as_str(),
                        "exit-http" | "trickle-http" | "stall-http"
                    ) {
                        std::fs::write(&args[3], b"requested").unwrap();
                        if args[1] == "stall-http" {
                            stream.write_all(b"HTTP/1.1 ").unwrap();
                            sleep();
                        }
                        for byte in b"HTTP/1.1 200 OK\r\n" {
                            if stream.write_all(&[*byte]).is_err() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                            if args[1] == "exit-http" {
                                return;
                            }
                        }
                        continue;
                    }
                    if std::mem::take(&mut delayed) {
                        std::thread::sleep(Duration::from_millis(700));
                    }
                    let status = if args[1] == "diagnostic-http"
                        && std::path::Path::new(&args[3]).exists()
                    {
                        "503 Unavailable"
                    } else {
                        "200 OK"
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                }
            }
        }
        Some("leaf") => {
            let listener = TcpListener::bind(&args[2]).unwrap();
            println!("leaf:{}", std::process::id());
            for mut stream in listener.incoming().flatten() {
                let _ = stream.write_all(b"owned-health\n");
            }
        }
        Some("health" | "health-late") => {
            let listener = TcpListener::bind(&args[2]).unwrap();
            println!("ready");
            for mut stream in listener.incoming().flatten() {
                if args[1] == "health-late" {
                    thread::sleep(Duration::from_millis(35));
                }
                let _ = stream.write_all(b"owned-health\n");
            }
        }
        Some("task-output") => {
            std::io::stdout().write_all(b"private-task-output").unwrap();
            std::io::stdout().flush().unwrap();
            std::io::stderr()
                .write_all(b"private-task-diagnostic")
                .unwrap();
            std::io::stderr().flush().unwrap();
        }
        Some("task-output-overflow") => {
            std::io::stdout().write_all(&[b'x'; 8192]).unwrap();
            std::io::stdout().flush().unwrap();
        }
        Some("task-output-tree" | "task-owned-tree") => {
            Command::new(std::env::current_exe().unwrap())
                .arg("leaf")
                .arg(&args[2])
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while TcpStream::connect(&args[2]).is_err() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            println!("parent-output");
            std::io::stdout().flush().unwrap();
            if args[1] == "task-owned-tree" {
                sleep();
            }
        }
        #[cfg(target_os = "linux")]
        Some("pty-v2") => {
            use std::io::Read;
            unsafe {
                let mut mode: libc::termios = std::mem::zeroed();
                assert_eq!(libc::tcgetattr(0, &mut mode), 0);
                libc::cfmakeraw(&mut mode);
                assert_eq!(libc::tcsetattr(0, libc::TCSANOW, &mode), 0);
            }
            println!("v2-ready");
            std::io::stdout().flush().unwrap();
            let mut bytes = vec![0u8; 48_000];
            std::io::stdin().read_exact(&mut bytes).unwrap();
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open("v2-input-receipt")
                .unwrap();
            file.write_all(&bytes).unwrap();
            file.sync_all().unwrap();
            bytes.fill(0);
            println!("v2-received");
            std::io::stdout().flush().unwrap();
            sleep();
        }
        #[cfg(target_os = "linux")]
        Some("pty") => {
            use std::io::IsTerminal;
            assert!(
                std::io::stdin().is_terminal()
                    && std::io::stdout().is_terminal()
                    && std::io::stderr().is_terminal()
            );
            assert_eq!(unsafe { libc::tcgetpgrp(0) }, std::process::id() as i32);
            let mut size: libc::winsize = unsafe { std::mem::zeroed() };
            loop {
                assert_eq!(unsafe { libc::ioctl(0, libc::TIOCGWINSZ, &mut size) }, 0);
                println!("size={}x{}", size.ws_row, size.ws_col);
                let mut line = String::new();
                if std::io::stdin().read_line(&mut line).unwrap() == 0 {
                    return;
                }
                if line == "burst\n" {
                    println!("{}end-burst", "x".repeat(131072));
                }
                if matches!(line.as_str(), "tail\n" | "finish\n") {
                    use std::io::Write;
                    println!("private-final-tail-witness");
                    std::io::stdout().flush().unwrap();
                    if let Some(path) = std::env::var_os("PTY_TAIL_READY") {
                        std::fs::write(path, b"ready").unwrap();
                    }
                    if line == "finish\n" {
                        return;
                    }
                }
                if line == "pause\n" {
                    // Canonical mode discards overlong lines. Use raw mode so
                    // the kernel must apply backpressure to the PTY master.
                    unsafe {
                        let mut mode: libc::termios = std::mem::zeroed();
                        assert_eq!(libc::tcgetattr(0, &mut mode), 0);
                        libc::cfmakeraw(&mut mode);
                        assert_eq!(libc::tcsetattr(0, libc::TCSANOW, &mode), 0);
                    }
                    println!("paused");
                    sleep();
                }
                println!("accepted={}", line.trim());
            }
        }
        Some("recurring-receipt") => {
            let get = |name: &str| std::env::var(name).unwrap_or_default();
            let action = get("SERVICE_LASSO_ACTION_ID");
            if !matches!(action.as_str(), "plain" | "handler")
                || get("SERVICE_LASSO_RUN_SOURCE") != "scheduler"
                || get("SERVICE_LASSO_WORKFLOW_ID") != format!("demo.{action}.fast")
                || get("SERVICE_LASSO_SCHEDULE_ID") != "fast"
                || !get("SERVICE_LASSO_ACTION_PAYLOAD_REF").is_empty()
                || get("SERVICE_LASSO_ACTION_PARAMS") != r#"{"slot":7}"#
            {
                std::process::exit(43);
            }
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open("data/recurring")
                .unwrap();
            writeln!(f, "{action}").unwrap();
            f.sync_all().unwrap();
        }
        Some("external-receipt") => {
            let env = |name: &str| std::env::var(name).unwrap_or_default();
            let source = env("SERVICE_LASSO_RUN_SOURCE");
            let reference = env("SERVICE_LASSO_ACTION_PAYLOAD_REF");
            if !matches!(source.as_str(), "dagu" | "scheduler")
                || env("SERVICE_LASSO_WORKFLOW_ID") != "external.workflow"
                || env("SERVICE_LASSO_SCHEDULE_ID") != "minute"
                || env("SERVICE_LASSO_ACTION_PARAMS") != r#"{"slot":7}"#
                || (!reference.is_empty()
                    && (reference != "request"
                        || !serde_json::from_str::<serde_json::Value>(&env(
                            "SERVICE_LASSO_ACTION_PAYLOAD",
                        ))
                        .is_ok_and(|v| v["input"].as_str().is_some_and(|s| s.len() == 48))))
            {
                std::process::exit(42);
            }
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open("data/deliveries")
                .unwrap();
            writeln!(f, "{source}|{reference}").unwrap();
            f.sync_all().unwrap();
        }
        Some("stored-task") => {
            let env = |key: &str| std::env::var(key).unwrap_or_default();
            let ok = env("SERVICE_LASSO_RUN_SOURCE") == "scheduler"
                && env("SERVICE_LASSO_ACTION_PAYLOAD_REF") == "request"
                && env("SERVICE_LASSO_ACTION_PAYLOAD_SOURCE") == "reference"
                && env("SERVICE_LASSO_SCHEDULE_ID") == "minute"
                && env("SERVICE_LASSO_WORKFLOW_ID") == "demo.stored.minute"
                && env("SERVICE_LASSO_ACTION_PARAMS") == "{}"
                && serde_json::from_str::<serde_json::Value>(&env("SERVICE_LASSO_ACTION_PAYLOAD"))
                    .is_ok_and(|v| v["input"].as_str().is_some_and(|s| s.len() == 48));
            if !ok {
                std::process::exit(42);
            }
            let mut marker = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("data/stored-effect")
                .unwrap();
            marker.write_all(b"x").unwrap();
        }
        #[cfg(unix)]
        Some("task-signal") => unsafe {
            libc::kill(std::process::id() as i32, libc::SIGKILL);
        },
        Some("task-success") => (),
        Some("broker-step") => {
            std::fs::write("data/first", b"ok").unwrap();
            for _ in 0..600 {
                if std::path::Path::new("data/proceed").is_file() {
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
            std::process::exit(41);
        }
        Some("task-first") => std::fs::write("data/first", b"ok").unwrap(),
        Some("task-next") => {
            assert_eq!(std::fs::read("data/first").unwrap(), b"ok");
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("data/effects")
                .unwrap();
            f.write_all(b"x").unwrap();
            if args.get(2).is_some_and(|s| s == "hold-after-sync") {
                f.sync_all().unwrap();
                sleep();
            }
        }
        Some("metrics-controlled") => {
            println!("started");
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline {
                if let Ok(code) = std::fs::read_to_string("end-run") {
                    std::fs::remove_file("end-run").unwrap();
                    eprint!("final fragment");
                    std::process::exit(code.parse().unwrap());
                }
                thread::sleep(Duration::from_millis(20));
            }
            std::process::exit(9);
        }
        Some("metrics-lines") => {
            for _ in 0..1001 {
                println!("record");
            }
            std::io::stdout().write_all(b"\n\r\n \nlast").unwrap();
            std::io::stderr().write_all(b"\n\r\nerror\r\n\r").unwrap();
            std::io::stdout().flush().unwrap();
            std::io::stderr().flush().unwrap();
            sleep();
        }
        Some("bundle-output") => {
            println!("split output");
            println!("token=private-note");
            eprintln!("diagnostic");
            std::io::stdout().flush().unwrap();
            std::io::stderr().flush().unwrap();
            sleep();
        }
        Some("capture") => {
            print!("split ");
            std::io::stdout().flush().unwrap();
            thread::sleep(Duration::from_millis(30));
            eprintln!("diagnostic");
            println!("output");
            println!("last");
            sleep();
        }
        Some("flood") => {
            let bytes = [b'x'; 4096];
            for _ in 0..512 {
                std::io::stdout().write_all(&bytes).unwrap();
                std::io::stderr().write_all(&bytes).unwrap();
            }
            sleep();
        }
        #[cfg(target_os = "linux")]
        Some("custodian-crash") => {
            // This fixture targets only its own dedicated creator, then exits.
            unsafe { libc::kill(libc::getppid(), libc::SIGKILL) };
            thread::sleep(Duration::from_millis(150));
        }
        Some("provider-alias") => {
            use std::{env, path::PathBuf};
            let command = PathBuf::from(env::var_os("ALIAS_COMMAND").unwrap());
            let root = PathBuf::from(env::var_os("ALIAS_ROOT").unwrap());
            let key = &args[2];
            assert_eq!(
                command.canonicalize().unwrap(),
                env::current_exe().unwrap().canonicalize().unwrap()
            );
            assert_eq!(command.parent().unwrap(), root);
            assert_eq!(env::var_os(key).unwrap(), command);
            assert_eq!(env::var_os(format!("{key}_HOME")).unwrap(), root);
            if key == "PYTHON" {
                assert_eq!(env::var_os("PYTHONPATH").unwrap(), root);
            }
            assert_eq!(env::var("MARKER").unwrap(), "consumer");
            assert_eq!(env::var("SERVICE_ID").unwrap(), "consumer");
            assert!(env::var_os("PATH").is_none());
            assert_ne!(root, env::current_dir().unwrap());
            std::fs::write("ready", "verified").unwrap();
            sleep();
        }
        Some("env") => {
            println!(
                "{}",
                std::env::var("LASSO_PROCESS_TEST_SECRET").unwrap_or("absent".into())
            );
            sleep();
        }
        Some("exit") => std::process::exit(7),
        Some("orphan") => {
            Command::new(std::env::current_exe().unwrap())
                .arg("leaf")
                .arg(&args[2])
                .spawn()
                .unwrap();
        }
        Some("owner") => {
            let spec = LaunchSpec {
                program: std::env::current_exe().unwrap(),
                lease_path: None,
                args: vec!["tree".into(), args[3].clone()],
                cwd: std::env::current_dir().unwrap(),
                env: fixture_env(),
                ports: vec![args[3].parse().unwrap()],
                health: Some(lasso_process::TcpHealth {
                    address: args[3].parse().unwrap(),
                    expected: b"owned-health\n".to_vec(),
                }),
                log_capacity: 1024,
                startup_timeout_ms: 2000,
            };
            let mut owner = OwnedService::start(&PathBuf::from(&args[2]), spec).unwrap();
            println!("owner-ready:{}", owner.status().unwrap().pid);
            std::io::stdout().flush().unwrap();
            let mut b = [0; 1];
            let _ = std::io::stdin().read(&mut b);
            owner.stop().unwrap();
        }
        _ => sleep(),
    }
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
