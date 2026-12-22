//! Native Windows signed-update acceptance; only disposable installations and owned fixtures.
#![cfg(windows)]
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const TOKEN: &str = "isolated-windows-update-owner-00000000000000";
struct Gateway {
    child: Child,
    events: mpsc::Receiver<Value>,
}
impl Gateway {
    fn event(&self, expected: &str) -> Value {
        let event = self
            .events
            .recv_timeout(Duration::from_secs(40))
            .expect("bounded gateway event");
        eprintln!("Windows signed update: {event}");
        assert_eq!(event["event"], expected);
        event
    }
    fn close(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..500 {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("gateway did not cleanly release owned installation");
    }
}
impl Drop for Gateway {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..500 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn request(host: &str, path: &str, mutation: bool) -> Value {
    let mut socket = TcpStream::connect(host).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let (verb, body) = if mutation {
        ("POST", r#"{"confirm":true}"#)
    } else {
        ("GET", "")
    };
    write!(socket, "{verb} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAuthorization: Bearer {TOKEN}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut output = String::new();
    socket.read_to_string(&mut output).unwrap();
    assert!(!output.contains(TOKEN));
    assert!(output.starts_with("HTTP/1.1 200 "), "{output}");
    serde_json::from_str(output.split_once("\r\n\r\n").unwrap().1).unwrap()
}
fn offer(root: &Path, key: &Ed25519KeyPair, sequence: u64, bytes: &[u8]) -> String {
    let digest = format!("{:x}", Sha256::digest(bytes));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let host = lasso_updater::host();
    let payload = json!({"product":"service-lasso-core-api","channel":"stable","sequence":sequence,"version":sequence.to_string(),"sourceCommit":"a".repeat(40),"repository":"service-lasso/service-lasso","host":host,"stateSchema":1,"protocol":1,"issued":now,"expires":now+600,"size":bytes.len(),"sha256":digest,"url":format!("https://github.com/service-lasso/service-lasso/releases/download/{sequence}/lasso-api-{host}{}", std::env::consts::EXE_SUFFIX)}).to_string();
    let envelope = json!({"key":"fixture","signature":key.sign(payload.as_bytes()).as_ref(),"payload":payload});
    if sequence > 1 {
        fs::write(root.join(format!("{digest}.download")), bytes).unwrap();
    }
    let temporary = root.join("incoming");
    fs::write(&temporary, envelope.to_string()).unwrap();
    let destination = root.join(if sequence == 1 {
        "baseline.json"
    } else {
        "offer.json"
    });
    // Windows rename cannot replace an existing file. Remove only this owned fixture's offer.
    if destination.exists() {
        fs::remove_file(&destination).unwrap();
    }
    fs::rename(temporary, destination).unwrap();
    digest
}
#[test]
fn signed_notification_activation_rollback_and_offline_recovery_preserve_service() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("installation");
    let workspace = dir.path().join("workspace");
    let catalog = dir.path().join("catalog");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    drop(lasso_state::create_private_workspace(&workspace).unwrap());
    fs::create_dir_all(catalog.join("demo")).unwrap();
    let bins = PathBuf::from(env!("CARGO_BIN_EXE_lasso-api"))
        .parent()
        .unwrap()
        .to_path_buf();
    let fixture = bins.join("lasso-process-fixture.exe");
    fs::write(
        catalog.join("demo/service.json"),
        json!({"id":"demo","name":"Update fixture","executable":fixture,"args":["sleep"]})
            .to_string(),
    )
    .unwrap();
    let key = Ed25519KeyPair::from_pkcs8(
        Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .unwrap()
            .as_ref(),
    )
    .unwrap();
    let config = dir.path().join("enrollment.json");
    fs::write(&config, json!({"root":root,"channel":"stable","keys":{"fixture":key.public_key().as_ref()},"revoked":[]}).to_string()).unwrap();
    let binary = fs::read(env!("CARGO_BIN_EXE_lasso-api")).unwrap();
    let baseline = offer(&root, &key, 1, &binary);
    let mut command = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    let mut child = command
        .args([
            &workspace,
            &catalog,
            &bins.join("lasso-process-custodian.exe"),
            &PathBuf::from(env!("CARGO_BIN_EXE_lasso-api")),
            &config,
        ])
        .env_clear()
        .env("PATH", "")
        .env("SystemRoot", std::env::var_os("SystemRoot").unwrap())
        .env("SERVICE_LASSO_API_TOKEN", TOKEN)
        .env(
            "LASSO_OBSERVER_TOKEN",
            "isolated-update-observer-00000000000000",
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.stdout.take().unwrap();
    let (send, events) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(output);
        loop {
            let mut line = String::new();
            if reader.by_ref().take(8192).read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            assert!(!line.contains(TOKEN));
            if send.send(serde_json::from_str(&line).unwrap()).is_err() {
                break;
            }
        }
    });
    let mut gateway = Gateway { child, events };
    let ready = gateway.event("ready");
    let host = ready["api"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap();
    let service = request(host, "/api/services/demo/start", true)["state"]["pid"].clone();
    assert!(service.is_number());
    let same_service = || {
        assert_eq!(
            request(host, "/api/services", false)["services"][0]["lifecycle"]["pid"],
            service
        );
    };
    let mut next_binary = binary.clone();
    next_binary.extend_from_slice(b"signed-native-update-fixture");
    let good = offer(&root, &key, 2, &next_binary);
    let available = gateway.event("available");
    assert_eq!(available["version"], "2");
    let versions = root.join(".service-lasso/native-state/versions");
    assert!(!versions.join(format!("{good}.exe")).exists());
    assert!(matches!(
        gateway.events.recv_timeout(Duration::from_secs(4)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    same_service();
    fs::write(root.join("policy.json"), r#"{"automatic":true}"#).unwrap();
    let activated = gateway.event("activated");
    assert_ne!(activated["pid"], ready["pid"]);
    same_service();
    assert!(versions.join(format!("{good}.exe")).exists());
    let wrong = fs::read(bins.join("lasso-process-fixture.exe")).unwrap();
    offer(&root, &key, 3, &wrong);
    gateway.event("available");
    let reverted = gateway.event("rolled_back");
    assert!(reverted["epoch"].as_u64().unwrap() > activated["epoch"].as_u64().unwrap());
    same_service();
    // This fixture uses the real API decision implementation, then exits itself when
    // its private marker appears. No process is opened or terminated by PID.
    let recovery = fs::read(bins.join("update-recovery-worker.exe")).unwrap();
    offer(&root, &key, 4, &recovery);
    gateway.event("available");
    gateway.event("activated");
    same_service();
    fs::remove_file(root.join("offer.json")).unwrap();
    for entry in fs::read_dir(&root).unwrap().flatten() {
        if entry.path().extension().is_some_and(|x| x == "download") {
            fs::remove_file(entry.path()).unwrap();
        }
    }
    fs::write(versions.join("exit-update-fixture"), b"owned-test-only").unwrap();
    gateway.event("recovered");
    gateway.event("recovered");
    gateway.event("rolled_back");
    same_service();
    assert!(versions.join(format!("{baseline}.exe")).exists());
    assert_eq!(request(host, "/api/health", false)["status"], "ok");
    assert_eq!(
        request(host, "/api/services/demo/stop", true)["state"]["running"],
        false
    );
    gateway.close();
    assert!(lasso_state::Workspace::open(&workspace).is_ok());
    let installation = lasso_state::Workspace::open(&root).unwrap();
    let journal = installation.read("core-update-v1").unwrap().unwrap();
    let active: Value =
        serde_json::from_str(journal["active"]["payload"].as_str().unwrap()).unwrap();
    assert_eq!(
        active["sha256"], good,
        "offline recovery must restore the signed known-good candidate"
    );
    drop(installation);
    dir.close()
        .expect("all owned installation files released and removed");
    eprintln!(
        "PASS native Windows signed notification, opt-in activation, wrong-worker rollback, offline recovery, same service PID and clean shutdown"
    );
}
