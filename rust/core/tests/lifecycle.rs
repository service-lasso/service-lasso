use lasso_native::runtime::Runtime;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
static STACK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Stack {
    _guard: std::sync::MutexGuard<'static, ()>,
    _dir: tempfile::TempDir,
    root: PathBuf,
    services: PathBuf,
    port: u16,
}
fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
}
fn put(base: &Path, id: &str, mut v: Value) {
    let folder = base.join(id);
    fs::create_dir_all(&folder).unwrap();
    v["id"] = json!(id);
    v["name"] = json!(id);
    fs::write(folder.join("service.json"), v.to_string()).unwrap();
}
impl Stack {
    fn new() -> Self {
        let guard = STACK_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        drop(lasso_state::create_private_workspace(&root).unwrap());
        let services = dir.path().join("services");
        let port = listener().local_addr().unwrap().port();
        put(
            &services,
            "db",
            json!({"executable":tool("fixture"),"args":["sleep"]}),
        );
        put(
            &services,
            "web",
            json!({"executable":tool("fixture"),"args":["tree","127.0.0.1:${SERVICE_PORT}"],"ports":{"service":port},"healthchecks":[{"type":"tcp","port":"${SERVICE_PORT}"}],"depend_on":["db"],"config":{"files":[{"path":"runtime/demo","content":"${SERVICE_PORT}"}]}}),
        );
        Self {
            _guard: guard,
            _dir: dir,
            root,
            services,
            port,
        }
    }
    fn open(&self) -> anyhow::Result<Runtime> {
        Runtime::open(&self.root, &self.services, &tool("custodian"))
    }
    fn spawn(&self) -> Child {
        Command::new(env!("CARGO_BIN_EXE_lasso-native"))
            .arg("supervise")
            .arg(&self.root)
            .arg(&self.services)
            .arg(tool("custodian"))
            .env("PATH", "")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }
    fn released(&self) {
        let end = Instant::now() + Duration::from_secs(8);
        while TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
            assert!(Instant::now() < end);
            thread::sleep(Duration::from_millis(30))
        }
    }
}
fn call(rt: &mut Runtime, action: &str, id: &str) -> anyhow::Result<Value> {
    rt.dispatch(serde_json::from_value(
        json!({"action":action,"generation":rt.revision(),"serviceId":id}),
    )?)
}
#[test]
fn dependency_rollback_fencing_restart_and_cleanup() {
    let stack = Stack::new();
    let mut rt = stack.open().unwrap();
    assert!(stack.open().is_err());
    assert_eq!(rt.workspace_root(), stack.root);
    assert_eq!(rt.physical_root(), stack.root.canonicalize().unwrap());
    assert!(rt.private_output("web").is_err());
    let foreign = TcpListener::bind(("127.0.0.1", stack.port)).unwrap();
    assert!(call(&mut rt, "start", "web").is_err());
    assert!(rt.launch_failed("web"));
    assert!(!rt.launch_failed("db"));
    assert!(!rt.running("db"));
    assert!(TcpStream::connect(foreign.local_addr().unwrap()).is_ok());
    drop(foreign);
    let old = rt.revision();
    let first = call(&mut rt, "start", "web").unwrap();
    assert!(!rt.launch_failed("web"));
    assert!(rt.running("db"));
    assert_eq!(first["healthy"], true);
    assert_eq!(
        rt.private_output("web").unwrap().pid,
        first["pid"].as_u64().unwrap() as u32
    );
    assert_eq!(call(&mut rt, "start", "web").unwrap()["pid"], first["pid"]);
    assert!(
        rt.dispatch(
            serde_json::from_value(json!({"action":"stop","generation":old,"serviceId":"web"}))
                .unwrap()
        )
        .is_err()
    );
    assert!(rt.stop_targets("db").is_err());
    assert_eq!(rt.stop_targets("web").unwrap(), ["web", "db"]);
    assert!(call(&mut rt, "stop", "db").is_err());
    assert!(
        call(&mut rt, "logs", "web").unwrap()["stdout"]
            .as_str()
            .unwrap()
            .contains("child:")
    );
    assert_ne!(
        call(&mut rt, "restart", "web").unwrap()["pid"],
        first["pid"]
    );
    call(&mut rt, "stop", "web").unwrap();
    assert!(!rt.running("db"));
    call(&mut rt, "start", "db").unwrap();
    call(&mut rt, "start", "web").unwrap();
    assert_eq!(rt.stop_targets("web").unwrap(), ["web"]);
    call(&mut rt, "stop", "web").unwrap();
    assert!(rt.running("db"));
    call(&mut rt, "stop", "db").unwrap();
    stack.released();
    drop(rt);
    assert!(!stack.open().unwrap().running("web"));
}
#[test]
fn pipe_owner_death_recovers_committed_stack_without_node() {
    let s = Stack::new();
    let mut child = s.spawn();
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut receive = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
    let generation = receive()["generation"].clone();
    for action in ["start", "stop"] {
        writeln!(
            input,
            "{}",
            json!({"action":action,"generation":generation,"serviceId":"web"})
        )
        .unwrap();
    }
    let ok = receive();
    assert_eq!(ok["ok"], true);
    assert_eq!(receive()["ok"], false);
    child.kill().unwrap();
    child.wait().unwrap();
    s.released();
    let mut rt = s.open().unwrap();
    let status = call(&mut rt, "status", "web").unwrap();
    assert_eq!(status["healthy"], true);
    assert_ne!(status["pid"], ok["result"]["pid"]);
    rt.shutdown().unwrap();
    s.released()
}
#[test]
fn kill_worker() {
    let Some(root) = std::env::var_os("SL_TEST_PHASE_ROOT") else {
        return;
    };
    let p = Path::new(&root);
    let mut rt = Runtime::open(
        &p.join("workspace"),
        &p.join("services"),
        &tool("custodian"),
    )
    .unwrap();
    rt.observe(|phase| {
        if phase == std::env::var("SL_TEST_PHASE").unwrap() {
            std::process::exit(79)
        }
    });
    call(&mut rt, "start", "web").unwrap();
    panic!("phase not reached")
}
#[test]
fn abrupt_exit_at_every_startup_phase() {
    for phase in [
        "preflight_reconciliation",
        "allocation_reserved",
        "configuration_materialized",
        "process_spawned",
        "ownership_persisted",
        "owned_readiness_proven",
        "generation_committed",
    ] {
        let s = Stack::new();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "kill_worker"])
            .env("SL_TEST_PHASE_ROOT", s._dir.path())
            .env("SL_TEST_PHASE", phase)
            .env("PATH", "")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(79), "{phase}");
        s.released();
        let mut rt = s.open().unwrap();
        assert_eq!(
            rt.running("web"),
            phase == "generation_committed",
            "{phase}"
        );
        call(&mut rt, "start", "web").unwrap();
        rt.shutdown().unwrap();
        s.released();
    }
}
#[test]
#[ignore = "requires GitHub release asset network"]
fn released_echo() {
    let s = Stack::new();
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services/echo-service/service.json");
    let mut m: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let held = [listener(), listener(), listener()];
    for (v, socket) in m["ports"].as_object_mut().unwrap().values_mut().zip(&held) {
        *v = json!(socket.local_addr().unwrap().port())
    }
    drop(held);
    put(&s.services, "echo-service", m.clone());
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "configure", "echo-service").is_err());
    assert!(call(&mut rt, "start", "echo-service").is_err());
    let install = call(&mut rt, "install", "echo-service").unwrap();
    println!("{install}");
    assert_eq!(install["reused"], false);
    for action in ["start", "health", "restart"] {
        assert_eq!(
            call(&mut rt, action, "echo-service").unwrap()["healthy"],
            true
        );
    }
    call(&mut rt, "stop", "echo-service").unwrap();
    let original = rt.inventory.digest.clone();
    let marker = s
        .root
        .join(".service-lasso/native-state/services/run/echo-service")
        .join(&original)
        .join("retain");
    fs::write(&marker, "user data").unwrap();
    let mut bad = m.clone();
    bad["artifact"]["source"]["tag"] = json!("missing-test-release");
    put(&s.services, "echo-service", bad);
    let offline = |rt: &mut Runtime| {
        rt.dispatch(serde_json::from_value(json!({"action":"update","offline":true,"serviceId":"echo-service","generation":rt.revision()})).unwrap())
    };
    assert!(offline(&mut rt).is_err());
    assert_eq!(rt.update_status("echo-service")["state"], "failed");
    assert_eq!(rt.inventory.digest, original);
    m["version"] = json!("0.3.0-next");
    put(&s.services, "echo-service", m);
    assert!(offline(&mut rt).is_err());
    assert_eq!(
        call(&mut rt, "update", "echo-service").unwrap()["sha256"],
        install["sha256"]
    );
    assert_eq!(offline(&mut rt).unwrap()["reused"], true);
    assert_eq!(rt.update_status("echo-service")["state"], "installed");
    assert_ne!(rt.inventory.digest, original);
    assert_eq!(
        call(&mut rt, "start", "echo-service").unwrap()["healthy"],
        true
    );
    assert_eq!(fs::read_to_string(marker).unwrap(), "user data");
    rt.shutdown().unwrap()
}

#[test]
fn transient_worker() {
    let id = std::env::var("SERVICE_ID");
    if !matches!(id.as_deref(), Ok("unstable" | "transient-db")) {
        return;
    }
    fs::write("ready", b"ok").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !Path::new("fail").exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = fs::remove_file("fail");
    if id.as_deref() == Ok("unstable") {
        std::process::exit(7)
    }
}
#[test]
fn retry_with_missing_dependency_degrades_until_recovered() {
    let s = Stack::new();
    put(
        &s.services,
        "transient-db",
        json!({"executable":std::env::current_exe().unwrap(),"args":["--exact","transient_worker"]}),
    );
    put(
        &s.services,
        "unstable",
        json!({"executable":std::env::current_exe().unwrap(),"args":["--exact","transient_worker"],"depend_on":["transient-db"],"restartPolicy":{"enabled":true,"onCrash":true,"maxAttempts":1,"backoffSeconds":0}}),
    );
    let mut rt = s.open().unwrap();
    call(&mut rt, "start", "unstable").unwrap();
    for id in ["transient-db", "unstable"] {
        let cwd = s
            .root
            .join(".service-lasso/native-state/services/run")
            .join(id)
            .join(&rt.inventory.digest);
        let deadline = Instant::now() + Duration::from_secs(8);
        while !cwd.join("ready").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        fs::write(cwd.join("fail"), "").unwrap();
        while rt.running(id) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
            rt.tick().unwrap();
        }
    }
    rt.tick().unwrap();
    assert!(rt.launch_failed("unstable"));
    assert!(!rt.running("unstable"));
    call(&mut rt, "start", "unstable").unwrap();
    assert!(!rt.launch_failed("unstable"));
    assert!(rt.running("transient-db"));
    call(&mut rt, "stop", "unstable").unwrap();
}
#[test]
fn automatic_restart_obeys_budget_and_stop() {
    let s = Stack::new();
    put(
        &s.services,
        "unstable",
        json!({"executable":std::env::current_exe().unwrap(),"args":["--exact","transient_worker"],"restartPolicy":{"enabled":true,"onCrash":true,"maxAttempts":1,"backoffSeconds":0}}),
    );
    let mut rt = s.open().unwrap();
    let cwd = s
        .root
        .join(".service-lasso/native-state/services/run/unstable")
        .join(&rt.inventory.digest);
    let pid = call(&mut rt, "start", "unstable").unwrap()["pid"].clone();
    for attempt in 0..2 {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cwd.join("ready").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        fs::remove_file(cwd.join("ready")).unwrap();
        fs::write(cwd.join("fail"), "").unwrap();
        while rt.running("unstable") {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
            rt.tick().unwrap()
        }
        rt.tick().unwrap();
        assert_eq!(rt.running("unstable"), attempt == 0);
        if attempt == 0 {
            assert_ne!(call(&mut rt, "status", "unstable").unwrap()["pid"], pid)
        }
    }
    drop(rt);
    let mut rt = s.open().unwrap();
    assert!(!rt.running("unstable"));
    let history = rt.recovery_history("unstable");
    assert_eq!(history[0]["reason"], "max_attempts");
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["reason"] == "crashed")
    );
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["reason"] == "healthy")
    );
    call(&mut rt, "start", "unstable").unwrap();
    call(&mut rt, "stop", "unstable").unwrap();
    rt.tick().unwrap();
    assert!(!rt.running("unstable"));
}
#[test]
fn provider_readiness_uses_consumer_arguments_without_provider_daemon() {
    let stack = Stack::new();
    put(
        &stack.services,
        "@node",
        json!({"role":"provider","executable":tool("fixture"),"args":["exit","7"],"env":{"PROVIDER_DECLARED":"yes"}}),
    );
    put(
        &stack.services,
        "consumer",
        json!({"execservice":"@node","args":["sleep"],"depend_on":["@node"]}),
    );
    let mut rt = stack.open().unwrap();
    assert!(call(&mut rt, "start", "consumer").is_err());
    assert!(!rt.running("consumer"));
    let provider = call(&mut rt, "configure", "@node").unwrap();
    assert_eq!(provider["healthy"], true);
    assert_eq!(provider["running"], false);
    assert!(call(&mut rt, "start", "consumer").unwrap()["running"] == true);
    assert!(!rt.running("@node"));
    assert!(rt.running("consumer"));
    use lasso_native::runtime::RuntimeAction::{Reload, StartAll};
    let start = rt.runtime_targets(StartAll).unwrap();
    assert!(!start.iter().any(|id| id == "@node"));
    let reload = rt.runtime_targets(Reload).unwrap();
    assert_eq!(reload, ["consumer"]);
    rt.apply_runtime(rt.revision(), Reload, &reload).unwrap();
    assert!(!rt.running("@node"));
    assert!(rt.running("consumer"));
    rt.shutdown().unwrap();
    assert!(!rt.running("consumer"));
}

#[test]
fn provider_preflight_failure_does_not_start_earlier_dependency() {
    let s = Stack::new();
    put(
        &s.services,
        "@node",
        json!({"role":"provider","executable":tool("fixture"),"depend_on":["db"]}),
    );
    put(
        &s.services,
        "consumer",
        json!({"execservice":"@node","args":["sleep"],"depend_on":["db","@node"]}),
    );
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "start", "consumer").is_err());
    assert!(!rt.running("db"));
    assert!(!rt.running("consumer"));
    assert!(
        !s.root
            .join(".service-lasso/native-state/services/run/db")
            .exists()
    );
}

#[test]
fn nonexistent_provider_program_is_not_healthy_or_configured() {
    let s = Stack::new();
    put(
        &s.services,
        "@node",
        json!({"role":"provider","executable":s.services.join("absent-executable")}),
    );
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "configure", "@node").is_err());
    let status = call(&mut rt, "status", "@node").unwrap();
    assert_eq!(status["healthy"], false);
    assert_eq!(status["configured"], false);
}

#[test]
fn daemonless_provider_readiness_allows_retry_and_rejects_changed_inputs() {
    let s = Stack::new();
    put(
        &s.services,
        "@node",
        json!({"role":"provider","executable":std::env::current_exe().unwrap(),"config":{"files":[{"path":"runtime/abi","content":"approved"}]}}),
    );
    put(
        &s.services,
        "unstable",
        json!({"execservice":"@node","args":["--exact","transient_worker"],"depend_on":["@node"],"restartPolicy":{"enabled":true,"onCrash":true,"maxAttempts":3,"backoffSeconds":0}}),
    );
    let mut rt = s.open().unwrap();
    call(&mut rt, "configure", "@node").unwrap();
    let pid = call(&mut rt, "start", "unstable").unwrap()["pid"].clone();
    let run = s.root.join(".service-lasso/native-state/services/run");
    let cwd = run.join("unstable").join(&rt.inventory.digest);
    let wait_ready = || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cwd.join("ready").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
    };
    wait_ready();
    fs::remove_file(cwd.join("ready")).unwrap();
    fs::write(cwd.join("fail"), "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.tick().unwrap();
        let status = call(&mut rt, "status", "unstable").unwrap();
        if status["running"] == true && status["pid"] != pid {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!rt.running("@node"));
    wait_ready();
    let reload = lasso_native::runtime::RuntimeAction::Reload;
    let plans = rt.runtime_targets(reload).unwrap();
    let revision = rt.revision();
    let owned_pid = rt.private_output("unstable").unwrap().pid;
    fs::write(
        run.join("@node")
            .join(&rt.inventory.digest)
            .join("runtime/abi"),
        "changed",
    )
    .unwrap();
    assert!(rt.apply_runtime(revision, reload, &plans).is_err());
    assert_eq!(rt.private_output("unstable").unwrap().pid, owned_pid);
    fs::remove_file(cwd.join("ready")).unwrap();
    fs::write(cwd.join("fail"), "").unwrap();
    while rt.running("unstable") {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
        rt.tick().unwrap();
    }
    for _ in 0..5 {
        rt.tick().unwrap();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!rt.running("unstable"));
    assert!(!rt.running("@node"));
    assert!(!cwd.join("ready").exists());
    rt.shutdown().unwrap();
}

#[test]
fn unconfirmed_portless_tree_blocks_reopen() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    call(&mut rt, "start", "db").unwrap();
    rt.shutdown().unwrap();
    drop(rt);
    let marker = s
        .root
        .join(".service-lasso/native-state/services/run/db/custody.lock");
    fs::write(&marker, b"active-custody-v1\n").unwrap();
    assert!(s.open().is_err());
    assert_eq!(fs::read(&marker).unwrap(), b"active-custody-v1\n");
}

#[test]
fn replay_after_lost_ack_and_crash_never_repeats_restart() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    let request = |rt: &Runtime, action: &str| {
        serde_json::from_value(json!({"action":action,"serviceId":"db","generation":rt.revision()}))
            .unwrap()
    };
    call(&mut rt, "start", "db").unwrap();
    let key = "a".repeat(64);
    let receipt = rt.execute_once(request(&rt, "restart"), &key).unwrap();
    let revision = rt.revision();
    assert_eq!(
        rt.execute_once(request(&rt, "restart"), &key).unwrap(),
        receipt
    );
    assert_eq!(rt.revision(), revision);
    assert!(rt.execute_once(request(&rt, "stop"), &key).is_err());
    assert_eq!(rt.audit().len(), 1);
    drop(rt);
    let mut rt = s.open().unwrap();
    let pid = call(&mut rt, "status", "db").unwrap()["pid"].clone();
    assert_eq!(
        rt.execute_once(request(&rt, "restart"), &key).unwrap(),
        receipt
    );
    assert_eq!(call(&mut rt, "status", "db").unwrap()["pid"], pid);
    assert_eq!(rt.audit().len(), 1);
    assert_eq!(rt.recovery_history("db").as_array().unwrap().len(), 1);
    rt.shutdown().unwrap();
}
#[test]
fn preserve_service_data_across_catalog_changes_and_refuse_config_drift() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    call(&mut rt, "start", "web").unwrap();
    let path = s
        .root
        .join(".service-lasso/native-state/services/run/web")
        .join(&rt.inventory.digest);
    let data = path.join("accepted");
    fs::write(&data, "retained").unwrap();
    rt.shutdown().unwrap();
    drop(rt);
    put(
        &s.services,
        "other",
        json!({"executable":tool("fixture"),"args":["sleep"]}),
    );
    let mut rt = s.open().unwrap();
    call(&mut rt, "start", "web").unwrap();
    assert_eq!(fs::read_to_string(&data).unwrap(), "retained");
    assert!(!path.parent().unwrap().join(&rt.inventory.digest).exists());
    call(&mut rt, "stop", "web").unwrap();
    fs::write(path.join("runtime/demo"), "external edit").unwrap();
    assert!(call(&mut rt, "start", "web").is_err());
    assert!(!rt.running("db"));
    assert_eq!(
        fs::read_to_string(path.join("runtime/demo")).unwrap(),
        "external edit"
    );
    assert_eq!(fs::read_to_string(data).unwrap(), "retained");
}

#[test]
fn sealed_audit_is_required_before_dispatch_and_reopen() {
    let stack = Stack::new();
    let mut rt = stack.open().unwrap();
    for i in 0..33 {
        rt.record_effect("db", "start", &format!("{i:064x}"), false)
            .unwrap();
    }
    drop(rt);
    let mut rt = stack.open().unwrap();
    let rows = rt.audit_projection().unwrap();
    assert_eq!(rows.len(), 33);
    assert!(
        rows.iter()
            .all(|r| r["verified"] == true && r.get("key").is_none())
    );
    let state = stack.root.join(".service-lasso/native-state");
    let path = fs::read_dir(state)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|s| s == "jsonl"))
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    let events = lasso_audit::verify_jsonl(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(events.len(), 32);
    assert!(
        events
            .iter()
            .all(|e| e["outcome"] == "failure" && e.get("key").is_none())
    );
    fs::write(&path, b"{}\n").unwrap();
    assert!(rt.audit_projection().is_err());
    let request = lasso_native::runtime::Request {
        generation: Some(rt.revision()),
        action: "start".into(),
        service_id: Some("db".into()),
        offline: false,
    };
    assert!(rt.dispatch(request).is_err());
    assert!(!rt.running("db"));
    drop(rt);
    assert!(stack.open().is_err());
    fs::write(&path, &bytes).unwrap();
    drop(stack.open().unwrap());
    fs::remove_file(path).unwrap();
    assert!(stack.open().is_err());
}
#[test]
fn operator_state_shares_lease_and_survives_reopen() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    assert!(rt.operations().unwrap().is_none());
    let previous = rt.revision();
    let accepted = json!({"operations":[]});
    rt.commit_operations(previous, accepted.clone()).unwrap();
    assert!(rt.commit_operations(previous, json!({})).is_err());
    assert!(
        rt.commit_operations(rt.revision(), json!({"bad":"x".repeat(256*1024)}))
            .is_err()
    );
    assert!(s.open().is_err());
    call(&mut rt, "start", "db").unwrap();
    rt.shutdown().unwrap();
    drop(rt);
    assert_eq!(s.open().unwrap().operations().unwrap(), Some(accepted));
}

#[test]
fn unsupported_launch_requirements_block_before_dependency_effects() {
    let s = Stack::new();
    for field in [
        "isolation",
        "broker",
        "requires",
        "setup",
        "execservice",
        "healthcheck",
        "hooks",
        "doctor",
    ] {
        let mut manifest =
            json!({"depend_on":["db"],"executable":tool("fixture"),"args":["sleep"]});
        manifest[field] = json!({"require":"hardened"});
        put(&s.services, "web", manifest);
        if let Ok(mut rt) = s.open() {
            assert!(call(&mut rt, "start", "web").is_err());
            assert!(!rt.running("db"));
            assert!(
                !s.root
                    .join(".service-lasso/native-state/services/run/db")
                    .exists()
            );
        }
    }
}

#[test]
fn retirement_rejects_ambiguous_effects_and_corrupt_committed_history() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    let key = "f".repeat(64);
    let other = "b".repeat(64);
    let now = "2000-01-01T00:00:00Z";
    let rows = json!({
        (key.clone()):{"operation":{"status":"cancelled","outcome":"cancelled","expiresAt":now}},
        (other.clone()):{"operation":{"status":"unknown_after_crash","outcome":"unknown_after_crash","expiresAt":now}}
    });
    rt.commit_operations(rt.revision(), rows).unwrap();
    drop(rt);
    let ws = lasso_state::Workspace::open(&s.root).unwrap();
    let orphan = ws.stage_receipts(b"uncommitted").unwrap();
    drop(ws);
    let mut rt = s.open().unwrap();
    assert!(!rt.retired_operation(&key));
    assert_eq!(rt.retire_expired_operations().unwrap(), 1);
    assert_eq!(rt.retire_expired_operations().unwrap(), 0);
    assert!(rt.retired_operation(&key));
    assert!(!rt.retired_operation(&other));
    assert!(rt.operations().unwrap().unwrap().get(&other).is_some());
    drop(rt);
    let mut rt = s.open().unwrap();
    let start = serde_json::from_value(
        json!({"action":"start","serviceId":"db","generation":rt.revision()}),
    )
    .unwrap();
    assert!(rt.execute_once(start, &key).is_err());
    assert!(!rt.running("db"));
    drop(rt);
    let ws = lasso_state::Workspace::open(&s.root).unwrap();
    let index = ws.read("lifecycle-v1").unwrap().unwrap()["retired_segments"].clone();
    let digest = index[0].as_str().unwrap();
    assert_ne!(orphan, digest);
    let file = s
        .root
        .join(".service-lasso/native-state")
        .join(format!("receipts-{digest}.json"));
    drop(ws);
    #[cfg(unix)]
    {
        let prior = file.with_extension("original");
        fs::rename(&file, &prior).unwrap();
        std::os::unix::fs::symlink(&prior, &file).unwrap();
        assert!(s.open().is_err());
        fs::remove_file(&file).unwrap();
        fs::rename(&prior, &file).unwrap();
    }
    fs::write(&file, b"{}").unwrap();
    assert!(s.open().is_err());
    fs::remove_file(file).unwrap();
    assert!(s.open().is_err());
}
#[test]
fn operator_capacity_accounts_for_other_records_without_poisoning_owner() {
    let s = Stack::new();
    let mut ws = lasso_state::Workspace::open(&s.root).unwrap();
    ws.commit(
        ws.generation().unwrap(),
        vec![lasso_state::Change::put(
            "other",
            json!(vec!["x".repeat(3900); 64]),
        )],
    )
    .unwrap();
    drop(ws);
    let mut rt = s.open().unwrap();
    let pid = call(&mut rt, "start", "db").unwrap()["pid"].clone();
    let revision = rt.revision();
    let value = json!({"bounded":vec!["y".repeat(3900);4]});
    assert!(!rt.operations_fit(&value, 0).unwrap());
    assert!(rt.commit_operations(revision, value).is_err());
    assert_eq!(rt.revision(), revision);
    assert_eq!(call(&mut rt, "status", "db").unwrap()["pid"], pid);
    assert!(rt.operations().unwrap().is_none());
    call(&mut rt, "stop", "db").unwrap();
    rt.shutdown().unwrap();
}

#[test]
fn data_worker() {
    if std::env::var("SERVICE_ID").as_deref() != Ok("writer") {
        return;
    }
    let cwd = std::env::current_dir().unwrap();
    for (key, path) in [
        ("SERVICE_ROOT", cwd.clone()),
        ("SERVICE_PATH", cwd.clone()),
        ("SERVICE_DATA_PATH", cwd.join("data")),
        ("SERVICE_STATE_ROOT", cwd.join(".state")),
    ] {
        assert_eq!(
            PathBuf::from(std::env::var_os(key).unwrap())
                .canonicalize()
                .unwrap(),
            path.canonicalize().unwrap()
        );
    }
    let data = PathBuf::from(std::env::var_os("SERVICE_DATA_PATH").unwrap());
    assert_eq!(
        fs::read_to_string("runtime/location").unwrap(),
        data.to_str().unwrap()
    );
    let marker = data.join("accepted");
    if marker.exists() {
        assert_eq!(fs::read(&marker).unwrap(), b"service-owned");
    } else {
        fs::write(marker, b"service-owned").unwrap();
    }
    fs::write(".state/ready", b"ok").unwrap();
    thread::sleep(Duration::from_secs(30));
}
#[test]
fn runtime_actions_are_ordered_fenced_and_rollback_new_launches() {
    use lasso_native::runtime::RuntimeAction::*;
    let s = Stack::new();
    put(
        &s.services,
        "off",
        json!({"enabled":false,"executable":tool("fixture"),"args":["sleep"]}),
    );
    let mut rt = s.open().unwrap();
    let planned = rt.runtime_targets(StartAll).unwrap();
    assert_eq!(planned, ["db", "web"]);
    let revision = rt.revision();
    assert!(rt.apply_runtime(revision, StartAll, &planned[1..]).is_err());
    let held = TcpListener::bind(("127.0.0.1", s.port)).unwrap();
    assert!(rt.apply_runtime(revision, StartAll, &planned).is_err());
    assert!(!rt.running("db"));
    let db = call(&mut rt, "start", "db").unwrap()["pid"].clone();
    assert!(rt.apply_runtime(revision, StartAll, &planned).is_err());
    let pending = rt.runtime_targets(StartAll).unwrap();
    assert_eq!(pending, ["web"]);
    assert!(rt.apply_runtime(rt.revision(), StartAll, &pending).is_err());
    assert_eq!(call(&mut rt, "status", "db").unwrap()["pid"], db);
    drop(held);
    rt.apply_runtime(rt.revision(), StartAll, &pending).unwrap();
    assert!(!rt.running("off"));
    assert!(rt.runtime_targets(StartAll).unwrap().is_empty());
    let reload = rt.runtime_targets(Reload).unwrap();
    assert_eq!(reload, planned);
    let web = call(&mut rt, "status", "web").unwrap()["pid"].clone();
    rt.apply_runtime(rt.revision(), Reload, &reload).unwrap();
    assert_ne!(call(&mut rt, "status", "web").unwrap()["pid"], web);
    assert_ne!(call(&mut rt, "status", "db").unwrap()["pid"], db);
    let stop = rt.runtime_targets(StopAll).unwrap();
    assert_eq!(stop, ["web", "db"]);
    rt.apply_runtime(rt.revision(), StopAll, &stop).unwrap();
    assert!(!rt.running("db") && !rt.running("web"));
    s.released();
}

#[test]
fn runtime_startup_is_opt_in_bound_to_catalog_and_applied_once() {
    use lasso_native::runtime::RuntimeAction::*;
    let s = Stack::new();
    put(
        &s.services,
        "auto",
        json!({"autostart":true,"depend_on":["db"],"executable":tool("fixture"),"args":["sleep"]}),
    );
    let mut rt = s.open().unwrap();
    assert!(!rt.autostart_enabled().unwrap());
    rt.apply_startup().unwrap();
    assert!(!rt.running("auto"));
    let rev = rt.revision();
    rt.apply_runtime(rev, SetAutostart(true), &[]).unwrap();
    assert!(rt.apply_runtime(rev, SetAutostart(false), &[]).is_err());
    assert!(rt.autostart_enabled().unwrap());
    assert!(!rt.running("auto"));
    rt.shutdown().unwrap();
    drop(rt);
    let mut rt = s.open().unwrap();
    assert!(!rt.running("auto"));
    rt.apply_startup().unwrap();
    assert!(rt.running("auto") && rt.running("db") && !rt.running("web"));
    call(&mut rt, "stop", "auto").unwrap();
    rt.apply_startup().unwrap();
    assert!(!rt.running("auto"));
    rt.shutdown().unwrap();
    drop(rt);
    put(
        &s.services,
        "new",
        json!({"autostart":true,"executable":tool("fixture"),"args":["sleep"]}),
    );
    let mut rt = s.open().unwrap();
    assert!(!rt.autostart_enabled().unwrap());
    rt.apply_startup().unwrap();
    assert!(!rt.running("new") && !rt.running("auto"));
    rt.apply_runtime(rt.revision(), SetAutostart(false), &[])
        .unwrap();
    assert!(!rt.autostart_enabled().unwrap());
    rt.shutdown().unwrap();
}

#[test]
fn stop_all_clears_suspended_intent_before_reopen() {
    use lasso_native::runtime::RuntimeAction::StopAll;
    let s = Stack::new();
    put(
        &s.services,
        "unstable",
        json!({"executable":std::env::current_exe().unwrap(),"args":["--exact","transient_worker"]}),
    );
    let mut rt = s.open().unwrap();
    call(&mut rt, "start", "unstable").unwrap();
    let cwd = s
        .root
        .join(".service-lasso/native-state/services/run/unstable")
        .join(&rt.inventory.digest);
    fs::write(cwd.join("fail"), "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.running("unstable") {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
        rt.tick().unwrap();
    }
    let targets = rt.runtime_targets(StopAll).unwrap();
    assert_eq!(targets, ["unstable"]);
    rt.apply_runtime(rt.revision(), StopAll, &targets).unwrap();
    assert!(rt.runtime_targets(StopAll).unwrap().is_empty());
    drop(rt);
    let mut rt = s.open().unwrap();
    assert!(rt.runtime_targets(StopAll).unwrap().is_empty());
    call(&mut rt, "start", "web").unwrap();
    call(&mut rt, "stop", "web").unwrap();
    assert!(!rt.running("db"));
}
#[test]
fn data_root_is_persistent_private_and_reserved() {
    let s = Stack::new();
    let mut manifest = json!({"executable":std::env::current_exe().unwrap(),"args":["--exact","data_worker"],"config":{"files":[{"path":"runtime/location","content":"${SERVICE_DATA_PATH}"}]}});
    put(&s.services, "writer", manifest.clone());
    let mut rt = s.open().unwrap();
    let cwd = s
        .root
        .join(".service-lasso/native-state/services/run/writer")
        .join(&rt.inventory.digest);
    for _ in 0..2 {
        call(&mut rt, "start", "writer").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cwd.join(".state/ready").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            fs::read(cwd.join("data/accepted")).unwrap(),
            b"service-owned"
        );
        assert!(!s.services.join("writer/data").exists());
        call(&mut rt, "stop", "writer").unwrap();
        fs::remove_file(cwd.join(".state/ready")).unwrap();
        rt.shutdown().unwrap();
        drop(rt);
        rt = s.open().unwrap();
    }
    #[cfg(unix)]
    {
        fs::rename(cwd.join("data"), cwd.join("kept")).unwrap();
        std::os::unix::fs::symlink(s.services.join("writer"), cwd.join("data")).unwrap();
        assert!(call(&mut rt, "start", "writer").is_err());
        assert!(!s.services.join("writer/accepted").exists());
    }
    drop(rt);
    manifest["env"] = json!({"SERVICE_DATA_PATH":"other"});
    manifest["depend_on"] = json!(["db"]);
    put(&s.services, "writer", manifest);
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "start", "writer").is_err());
    assert!(!rt.running("db"));
}

#[test]
fn explicit_configuration_is_fenced_repeatable_and_read_only_on_drift() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    assert_eq!(call(&mut rt, "status", "web").unwrap()["configured"], false);
    let stale = rt.revision();
    let request = |generation| {
        serde_json::from_value(
            json!({"action":"configure", "generation":generation,"serviceId":"web"}),
        )
        .unwrap()
    };
    let key = "c".repeat(64);
    let configured = rt.execute_once(request(stale), &key).unwrap();
    assert_eq!(configured["configured"], true);
    assert_eq!(configured["running"], false);
    assert!(!rt.running("db"));
    assert!(rt.private_output("web").is_err());
    assert!(rt.dispatch(request(stale)).is_err());
    let revision = rt.revision();
    assert_eq!(
        rt.execute_once(request(revision), &key).unwrap(),
        configured
    );
    assert_eq!(rt.revision(), revision);
    let run = s
        .root
        .join(".service-lasso/native-state/services/run/web")
        .join(&rt.inventory.digest);
    assert_eq!(
        fs::read_to_string(run.join("runtime/demo")).unwrap(),
        s.port.to_string()
    );
    assert!(!s.services.join("web/runtime").exists());
    fs::write(run.join("data/retained"), "owned-data").unwrap();
    assert_eq!(
        call(&mut rt, "configure", "web").unwrap()["configured"],
        true
    );
    assert_eq!(
        fs::read_to_string(run.join("data/retained")).unwrap(),
        "owned-data"
    );
    fs::write(run.join("runtime/demo"), "private-changed-value").unwrap();
    let revision = rt.revision();
    let status = call(&mut rt, "status", "web").unwrap();
    assert_eq!(status["configured"], false);
    assert!(!status.to_string().contains("private-changed-value"));
    assert_eq!(rt.revision(), revision);
    assert!(call(&mut rt, "configure", "web").is_err());
    assert_eq!(
        fs::read_to_string(run.join("runtime/demo")).unwrap(),
        "private-changed-value"
    );
    fs::remove_file(run.join("runtime/demo")).unwrap();
    assert_eq!(call(&mut rt, "status", "web").unwrap()["configured"], false);
    assert!(call(&mut rt, "configure", "web").is_err());
    fs::write(run.join("runtime/demo"), s.port.to_string()).unwrap();
    drop(rt);
    let mut rt = s.open().unwrap();
    assert_eq!(call(&mut rt, "status", "web").unwrap()["configured"], true);
    assert_eq!(call(&mut rt, "start", "web").unwrap()["running"], true);
    assert!(call(&mut rt, "configure", "web").is_err());
    call(&mut rt, "stop", "web").unwrap();
    assert_eq!(
        fs::read_to_string(run.join("data/retained")).unwrap(),
        "owned-data"
    );
}

#[test]
fn configuration_rejects_unsupported_policy_before_files() {
    let s = Stack::new();
    put(
        &s.services,
        "web",
        json!({"executable":tool("fixture"),"args":["sleep"],"hooks":{},"config":{"files":[{"path":"runtime/demo","content":"secret"}]}}),
    );
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "configure", "web").is_err());
    assert!(
        !s.root
            .join(".service-lasso/native-state/services/run/web")
            .exists()
    );
}

#[test]
fn staged_catalog_update_survives_reopen_and_rejects_corruption() {
    use lasso_catalog::{Candidate, Host, Receipt, resolve};
    use lasso_native::runtime::ReleaseAction::*;
    use sha2::{Digest, Sha256};
    let stack = Stack::new();
    let id = "pinned";
    let digest = |data: &[u8]| format!("{:x}", Sha256::digest(data));
    let new = Candidate {
        tag: "v2".into(),
        sha256: digest(b"next"),
    };
    let mut m = json!({"id":id,"name":id,"version":"1","artifact":{"kind":"archive","source":{"type":"github-release","repo":"owner/repo","tag":"v1"},"platforms":{"default":{"command":"tool","archiveType":"zip","assetName":"test.zip","sha256":digest(b"prior")}}},"updates":{"mode":"install","track":"v2","candidate":new}});
    m["updates"]["candidate"]["sha256"] = json!(new.sha256.to_ascii_uppercase());
    put(&stack.services, id, m.clone());
    let mut workspace = lasso_state::Workspace::open(&stack.root).unwrap();
    let source = lasso_native::runtime::inbox::fresh_inbox_document(&workspace).unwrap();
    workspace
        .commit(
            0,
            vec![lasso_state::Change::put(
                lasso_native::runtime::inbox::KEY,
                source,
            )],
        )
        .unwrap();
    drop(workspace);
    let mut rt = stack.open().unwrap();
    let base = resolve(&m, &Host::current()).unwrap();
    let cache = rt
        .physical_root()
        .join(".service-lasso/native-state/services/artifacts");
    let mut command = PathBuf::new();
    for (selection, data) in [
        (base.clone(), "prior"),
        (new.selection(&base).unwrap(), "next"),
    ] {
        let active = cache.join(digest(&serde_json::to_vec(&selection).unwrap()));
        let root = active.join("payload");
        fs::create_dir_all(&root).unwrap();
        command = root.join("tool");
        fs::write(&command, data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&command, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let receipt = Receipt {
            selection,
            sha256: digest(data.as_bytes()),
            size: data.len() as u64,
            root,
            command: command.clone(),
            args: vec![],
            reused: false,
            files: [("tool".into(), digest(data.as_bytes()))].into(),
        };
        fs::write(
            active.join("receipt.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
    }
    let install = |rt: &mut Runtime| {
        rt.dispatch(serde_json::from_value(json!({"action":"install","offline":true,"serviceId":id,"generation":rt.revision()})).unwrap())
    };
    assert_eq!(install(&mut rt).unwrap()["sha256"], digest(b"prior"));
    let rev = rt.revision();
    assert!(rt.release_plan(id, Download).is_err());
    rt.apply_release(rev, id, Check, true).unwrap();
    assert!(rt.apply_release(rev, id, Download, true).is_err());
    assert_eq!(rt.release_status(id).unwrap()["state"], "available");
    assert!(rt.release_plan(id, Install).is_err());
    rt.apply_release(rt.revision(), id, Download, true).unwrap();
    assert_eq!(
        rt.release_status(id).unwrap()["state"],
        "downloadedCandidate"
    );
    drop(rt);
    let mut rt = stack.open().unwrap();
    assert_eq!(
        rt.release_status(id).unwrap()["downloadedCandidate"]["tag"],
        "v2"
    );
    fs::write(&command, b"tampered").unwrap();
    assert!(rt.apply_release(rt.revision(), id, Install, true).is_err());
    assert_eq!(install(&mut rt).unwrap()["sha256"], digest(b"prior"));
    fs::write(&command, b"next").unwrap();
    rt.apply_release(rt.revision(), id, Install, true).unwrap();
    assert!(rt.release_plan(id, Install).is_err());
    drop(rt);
    let mut rt = stack.open().unwrap();
    assert_eq!(install(&mut rt).unwrap()["sha256"], new.sha256);
    rt.apply_release(rt.revision(), id, Check, true).unwrap();
    assert_eq!(
        rt.release_status(id).unwrap()["lastCheck"]["status"],
        "latest"
    );
    m["artifact"]["source"]["repo"] = json!("other/repo");
    put(&stack.services, id, m);
    assert!(rt.apply_release(rt.revision(), id, Check, true).is_err());
}
#[cfg(unix)]
#[test]
fn configuration_status_rejects_redirected_declarations_and_ancestors() {
    use std::os::unix::fs::symlink;
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    call(&mut rt, "configure", "web").unwrap();
    let service = s.root.join(".service-lasso/native-state/services/run/web");
    let run = service.join(&rt.inventory.digest);
    let outside = s._dir.path().join("outside");
    fs::write(&outside, s.port.to_string()).unwrap();
    fs::remove_file(run.join("runtime/demo")).unwrap();
    symlink(&outside, run.join("runtime/demo")).unwrap();
    assert_eq!(call(&mut rt, "status", "web").unwrap()["configured"], false);
    assert!(call(&mut rt, "configure", "web").is_err());
    fs::remove_file(run.join("runtime/demo")).unwrap();
    fs::write(run.join("runtime/demo"), s.port.to_string()).unwrap();
    let original = service.with_file_name("kept");
    fs::rename(&service, &original).unwrap();
    symlink(&original, &service).unwrap();
    assert_eq!(call(&mut rt, "status", "web").unwrap()["configured"], false);
    assert!(call(&mut rt, "configure", "web").is_err());
    assert_eq!(fs::read_to_string(&outside).unwrap(), s.port.to_string());
}

#[test]
fn configure_requires_explicit_artifact_installation_without_fetching() {
    let s = Stack::new();
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services/echo-service/service.json");
    let m: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    put(&s.services, "echo-service", m);
    let mut rt = s.open().unwrap();
    let revision = rt.revision();
    assert!(
        call(&mut rt, "configure", "echo-service")
            .unwrap_err()
            .to_string()
            .contains("explicit installation")
    );
    assert_eq!(revision, rt.revision());
    assert!(
        !s.root
            .join(".service-lasso/native-state/services/artifacts")
            .exists()
    );
    assert!(
        !s.root
            .join(".service-lasso/native-state/services/run/echo-service")
            .exists()
    );
}

#[test]
fn declared_setup_orders_checks_outputs_and_refuses_unbound_inputs() {
    let s = Stack::new();
    let exe = tool("fixture");
    let id = "provision";
    use sha2::{Digest, Sha256};
    let pin = format!("{:x}", Sha256::digest(fs::read(&exe).unwrap()));
    put(
        &s.services,
        id,
        json!({"executable":exe,"args":["sleep"],"setup":{"nativeSubcommandsSha256":pin,"steps":{
            "first":{"executable":exe,"args":["task-first"],"outputs":["data/first"]},
            "finish":{"executable":exe,"args":["task-next"],"depend_on":["first"],"rerun":"ifMissing","creates":["data/effects"]},
            "script":{"executable":exe,"args":["worker.py"]},
        "classpath":{"executable":exe,"args":["-cp","classes"]},
        "directory":{"executable":exe,"args":["task-first"],"outputs":["data/result"]},
        "cycle":{"executable":exe,"depend_on":["cycle"]},
            "wrong":{"executable":"other","args":["task-success"]},
            "exit":{"executable":exe,"args":["exit"]},
            "missing":{"executable":exe,"args":["task-success"],"outputs":["data/missing"]},
            "path":{"executable":exe,"args":["task-success"],"outputs":["data/../escape"]},
            "timeout":{"executable":exe,"args":["sleep"],"timeoutSeconds":1}
          }}}),
    );
    let mut rt = s.open().unwrap();
    for bad in [
        "unknown",
        "cycle",
        "wrong",
        "path",
        "../finish",
        "script",
        "classpath",
    ] {
        assert!(rt.setup_binding(id, bad).is_err(), "{bad}");
    }
    let cwd = s
        .root
        .join(".service-lasso/native-state/services/run/provision")
        .join(&rt.inventory.digest);
    let hash = rt.setup_binding(id, "finish").unwrap();
    assert!(rt.apply_setup(rt.revision(), id, "first", &hash).is_err());
    assert!(!cwd.exists());
    let revision = rt.revision();
    rt.apply_setup(revision, id, "finish", &hash).unwrap();
    assert!(rt.apply_setup(revision, id, "finish", &hash).is_err());
    rt.apply_setup(rt.revision(), id, "finish", &hash).unwrap();
    assert_eq!(fs::read(cwd.join("data/effects")).unwrap(), b"x");
    fs::create_dir(cwd.join("data/result")).unwrap();
    fs::write(cwd.join("task-next"), "script").unwrap();
    assert!(rt.setup_binding(id, "finish").is_err());
    fs::remove_file(cwd.join("task-next")).unwrap();
    for bad in ["exit", "missing", "timeout", "directory"] {
        let binding = rt.setup_binding(id, bad).unwrap();
        assert!(
            rt.apply_setup(rt.revision(), id, bad, &binding).is_err(),
            "{bad}"
        );
    }
    drop(rt);
    let mut rt = s.open().unwrap();
    rt.apply_setup(rt.revision(), id, "finish", &hash).unwrap();
    assert_eq!(fs::read(cwd.join("data/effects")).unwrap(), b"x");
}

#[test]
fn platform_commandline_overrides_argv_without_a_shell() {
    let s = Stack::new();
    let platform = lasso_native::manifest::host().0;
    let service = |line: &str| {
        json!({"executable":tool("fixture"),"args":["sleep"],"ports":{"service":s.port},
      "commandline":{"default":"sleep",(platform):line},"healthchecks":[{"type":"tcp","port":"${SERVICE_PORT}"}]})
    };
    put(
        &s.services,
        "selected",
        service(r#"leaf "127.0.0.1:${SERVICE_PORT}" "; echo literal""#),
    );
    let mut rt = s.open().unwrap();
    assert_eq!(call(&mut rt, "start", "selected").unwrap()["healthy"], true);
    call(&mut rt, "stop", "selected").unwrap();
    s.released();
    drop(rt);
    for line in [
        "leaf 'unclosed",
        "leaf ${UNDECLARED}",
        "leaf ${endpoint.unknown.port}",
    ] {
        put(&s.services, "selected", service(line));
        let mut rt = s.open().unwrap();
        assert!(call(&mut rt, "start", "selected").is_err());
        s.released();
    }
}

#[test]
fn endpoint_selectors_bind_real_health_and_refuse_occupied_ports() {
    let s = Stack::new();
    let held = listener();
    let port = held.local_addr().unwrap().port();
    let manifest = json!({"executable":tool("fixture"),
      "endpoints":[{"id":"control","kind":"network","direction":"inbound","label":"Control","exposure":"local",
      "bind":"127.0.0.1","transport":"tcp","protocol":"tcp","port":{"strategy":"preferred","default":port}}],
      "env":{"LISTEN":"${endpoint.control.bind}:${endpoint.control.port}"},
      "commandline":{"default":"leaf ${LISTEN}"},
      "healthchecks":[{"type":"tcp","port":"${endpoint.control.port}"}]});
    put(&s.services, "selected", manifest.clone());
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "start", "selected").is_err());
    drop(held);
    assert_eq!(call(&mut rt, "start", "selected").unwrap()["healthy"], true);
    call(&mut rt, "stop", "selected").unwrap();
    let _released = TcpListener::bind(("127.0.0.1", port)).unwrap();
    for (key, value) in [
        ("bind", json!("0.0.0.0")),
        ("exposure", json!("public")),
        ("port", json!({"strategy":"automatic"})),
    ] {
        let mut bad = manifest.clone();
        bad["endpoints"][0][key] = value;
        assert!(lasso_native::endpoints::allocate(&bad).is_err());
    }
}

#[test]
fn owned_slow_http_rolls_back_on_exit_and_trickle() {
    for (mode, timeout, retries) in [("exit-http", 5000, 3), ("trickle-http", 650, 1)] {
        let stack = Stack::new();
        let marker = stack._dir.path().join("requested");
        put(
            &stack.services,
            "web",
            json!({
                "executable":tool("fixture"),"args":[mode,stack.port.to_string(),marker],
                "ports":{"service":stack.port},"depend_on":["db"],
                "healthchecks":[{"type":"http","url":"http://127.0.0.1:${SERVICE_PORT}/health",
                    "timeout":timeout,"start_period":350,"interval":3000,"retries":retries}]
            }),
        );
        let mut rt = stack.open().unwrap();
        let start = Instant::now();
        assert!(call(&mut rt, "start", "web").is_err());
        let elapsed = start.elapsed();
        assert_eq!(fs::read(marker).unwrap(), b"requested");
        assert!(elapsed < Duration::from_secs(3), "{mode}: {elapsed:?}");
        if mode == "trickle-http" {
            assert!(elapsed >= Duration::from_millis(990));
        }
        assert!(!rt.running("web") && !rt.running("db"));
        rt.shutdown().unwrap();
    }
}

#[test]
fn ordered_readiness_honors_required_retries_and_rolls_back_owned_children() {
    let stack = Stack::new();
    let target = |args: &str, checks: Value| {
        json!({"executable":tool("fixture"),"args":[args],
        "ports":{"service":stack.port},"healthchecks":checks,"depend_on":["db"]})
    };
    let tcp =
        json!({"type":"tcp","port":"${SERVICE_PORT}","retries":3,"interval":75,"start_period":40});
    put(&stack.services, "web", target("sleep", json!([tcp])));
    {
        let mut rt = stack.open().unwrap();
        let now = Instant::now();
        assert!(call(&mut rt, "start", "web").is_err());
        assert!(now.elapsed() >= Duration::from_millis(190));
        assert!(!rt.running("web") && !rt.running("db"));
        rt.shutdown().unwrap();
    }
    let mut optional = tcp.clone();
    optional["required"] = json!(false);
    optional["interval"] = json!(10000);
    put(
        &stack.services,
        "web",
        target(
            "sleep",
            json!([optional,{"type":"process","start_period":60}]),
        ),
    );
    {
        let mut rt = stack.open().unwrap();
        let now = Instant::now();
        assert_eq!(call(&mut rt, "start", "web").unwrap()["healthy"], true);
        assert!(now.elapsed() >= Duration::from_millis(100));
        rt.shutdown().unwrap();
    }
    put(
        &stack.services,
        "web",
        target(
            "exit",
            json!([{"type":"process","required":false,"start_period":250}]),
        ),
    );
    let mut rt = stack.open().unwrap();
    assert!(call(&mut rt, "start", "web").is_err());
    assert!(!rt.running("web") && !rt.running("db"));
    rt.shutdown().unwrap();
}

#[test]
fn explicit_release_retires_only_obsolete_suspension() {
    use lasso_native::runtime::RuntimeAction::{SetAutostart, StopAll};
    for fleet in [false, true] {
        let s = Stack::new();
        put(
            &s.services,
            "auto",
            json!({"autostart":true,"executable":tool("fixture"),"args":["sleep"]}),
        );
        put(
            &s.services,
            "transient-db",
            json!({"executable":std::env::current_exe().unwrap(),"args":["--exact","transient_worker"]}),
        );
        for id in ["left", "right"] {
            put(
                &s.services,
                id,
                json!({"depend_on":["transient-db"],"executable":tool("fixture"),"args":["sleep"]}),
            );
        }
        let mut rt = s.open().unwrap();
        rt.apply_runtime(rt.revision(), SetAutostart(true), &[])
            .unwrap();
        for id in ["left", "right"] {
            call(&mut rt, "start", id).unwrap();
        }
        let dir = s
            .root
            .join(".service-lasso/native-state/services/run/transient-db")
            .join(&rt.inventory.digest);
        fs::write(dir.join("fail"), "").unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        while rt.running("transient-db") {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
            rt.tick().unwrap();
        }
        assert!(call(&mut rt, "stop", "transient-db").is_err());
        call(&mut rt, "stop", "left").unwrap();
        drop(rt);
        let mut rt = s.open().unwrap();
        rt.apply_startup().unwrap();
        assert!(!rt.running("right") && !rt.running("transient-db") && !rt.running("auto"));
        assert_eq!(rt.runtime_targets(StopAll).unwrap(), ["right"]);
        if fleet {
            let targets = rt.runtime_targets(StopAll).unwrap();
            rt.apply_runtime(rt.revision(), StopAll, &targets).unwrap();
        } else {
            call(&mut rt, "stop", "right").unwrap();
        }
        rt.shutdown().unwrap();
        drop(rt);
        let mut rt = s.open().unwrap();
        rt.apply_startup().unwrap();
        assert!(
            rt.running("auto"),
            "released dependency still suppresses startup (fleet={fleet})"
        );
        assert!(!rt.running("right") && !rt.running("transient-db"));
        rt.shutdown().unwrap();
    }
}

#[test]
fn ranged_endpoint_wraps_and_releases_partial_reservations() {
    let s = Stack::new();
    let (preferred, alternate) = (0..100)
        .find_map(|_| {
            let held = listener();
            let n = held.local_addr().unwrap().port();
            if n < 1025 {
                return None;
            }
            TcpListener::bind(("127.0.0.1", n - 1))
                .ok()
                .map(|other| (held, other))
        })
        .expect("neighboring loopback pair");
    let port = preferred.local_addr().unwrap().port();
    let manifest = json!({"executable":tool("fixture"),
      "endpoints":[{"id":"control","kind":"network","direction":"inbound","label":"Control","exposure":"local",
      "bind":"127.0.0.1","transport":"tcp","protocol":"tcp","port":{"strategy":"preferred","default":port,
      "range":{"start":port-1,"end":port}}}],
      "env":{"LISTEN":"${endpoint.control.bind}:${endpoint.control.port}"},
      "commandline":{"default":"leaf ${LISTEN}"},
      "healthchecks":[{"type":"tcp","port":"${endpoint.control.port}"}]});
    put(&s.services, "ranged", manifest.clone());
    let mut files = manifest;
    files["config"] = json!({"files":[{"path":"runtime/assigned","content":"${LISTEN}"}]});
    put(&s.services, "rendered", files);
    let mut rt = s.open().unwrap();
    assert!(call(&mut rt, "start", "ranged").is_err());
    drop(alternate);
    assert_eq!(call(&mut rt, "start", "ranged").unwrap()["healthy"], true);
    assert!(TcpListener::bind(("127.0.0.1", port - 1)).is_err());
    assert_eq!(rt.config_drift("ranged").unwrap()["summary"]["drifted"], 0);
    call(&mut rt, "stop", "ranged").unwrap();
    assert_eq!(call(&mut rt, "start", "rendered").unwrap()["healthy"], true);
    let path = s
        .root
        .join(".service-lasso/native-state/services/run/rendered")
        .join(&rt.inventory.digest)
        .join("runtime/assigned");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!("127.0.0.1:{}", port - 1)
    );
    assert_eq!(
        rt.config_drift("rendered").unwrap()["summary"]["unchanged"],
        1
    );
    call(&mut rt, "stop", "rendered").unwrap();
    drop(preferred);
    assert_eq!(call(&mut rt, "start", "ranged").unwrap()["healthy"], true);
    assert!(TcpListener::bind(("127.0.0.1", port)).is_err());
    call(&mut rt, "stop", "ranged").unwrap();
}

#[test]
fn isolation_is_checked_before_dependency_launch() {
    let s = Stack::new();
    for require in ["hardened", "dedicated-user", "limits", "none"] {
        put(
            &s.services,
            "web",
            json!({"depend_on":["db"],"executable":tool("fixture"),"args":["sleep"],"isolation":{"require":require,"limits":{"cpuPercent":25},"mode":"compose-scripts","workspace":["var"]}}),
        );
        let mut rt = s.open().unwrap();
        for action in ["start", "restart"] {
            let outcome = call(&mut rt, action, "web");
            assert_eq!(
                outcome.is_ok(),
                require == "none",
                "{action} {require}: {outcome:?}"
            );
            assert_eq!(rt.running("web"), require == "none");
            assert_eq!(rt.running("db"), require == "none");
        }
    }
}

#[test]
fn isolation_refusal_keeps_live_restart_target_and_dependency() {
    let s = Stack::new();
    let mut rt = s.open().unwrap();
    call(&mut rt, "start", "web").unwrap();
    let owners = ["web", "db"].map(|id| rt.private_output(id).unwrap().pid);
    let before = rt.revision();
    for blocked in ["web", "db"] {
        for policy in [
            json!({"require":"limits"}),
            json!({"require":"dedicated-user"}),
            json!({"require":"hardened"}),
            json!({"mode":"unknown"}),
        ] {
            // Inject the policy at the admission boundary, independently of
            // the on-disk drift guard, with real desired owners already live.
            rt.inventory.services.get_mut(blocked).unwrap()["isolation"] = policy;
            let err = call(&mut rt, "restart", "web").unwrap_err();
            assert!(err.to_string().contains("isolation"), "{err}");
            assert_eq!(rt.revision(), before);
            assert_eq!(
                ["web", "db"].map(|id| rt.private_output(id).unwrap().pid),
                owners
            );
        }
        rt.inventory
            .services
            .get_mut(blocked)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("isolation");
    }
}
#[test]
fn selected_setup_advances_owned_tasks_and_stops_between_effects() {
    use lasso_native::runtime::SetupState;
    use sha2::{Digest, Sha256};
    let s = Stack::new();
    let exe = tool("fixture");
    let id = "provision";
    let pin = format!("{:x}", Sha256::digest(fs::read(&exe).unwrap()));
    put(
        &s.services,
        id,
        json!({"executable":exe,"args":["sleep"],"setup":{"nativeSubcommandsSha256":pin,"steps":{
            "first":{"executable":exe,"args":["task-first"],"outputs":["data/first"]},
            "finish":{"executable":exe,"args":["task-next"],"depend_on":["first"],"rerun":"ifMissing","creates":["data/effects"]},
            "missing":{"executable":exe,"args":["task-success"],"outputs":["data/missing"]},
            "exit":{"executable":exe,"args":["exit"]},
            "timeout":{"executable":exe,"args":["sleep"],"timeoutSeconds":1},
            "hold":{"executable":exe,"args":["sleep"],"timeoutSeconds":30},
            "after":{"executable":exe,"args":["task-next"],"depend_on":["hold"]}
        }}}),
    );
    let mut rt = s.open().unwrap();
    let cwd = s
        .root
        .join(".service-lasso/native-state/services/run/provision")
        .join(&rt.inventory.digest);
    let settle = |rt: &mut lasso_native::runtime::Runtime| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            let state = rt.advance_selected_setup();
            if state != SetupState::Pending {
                return state;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let hash = rt.setup_binding(id, "after").unwrap();
    assert!(rt.begin_selected_setup(id, "first", &hash).is_err());
    rt.begin_selected_setup(id, "after", &hash).unwrap();
    assert!(rt.begin_selected_setup(id, "after", &hash).is_err());
    assert!(rt.apply_setup(rt.revision(), id, "after", &hash).is_err());
    assert_eq!(rt.advance_selected_setup(), SetupState::Pending);
    std::thread::sleep(std::time::Duration::from_millis(250));
    rt.cancel_selected_setup().unwrap();
    assert_eq!(settle(&mut rt), SetupState::Cancelled);
    assert!(!cwd.join("data/effects").exists());
    for step in ["exit", "missing", "timeout", "finish", "finish"] {
        let hash = rt.setup_binding(id, step).unwrap();
        rt.begin_selected_setup(id, step, &hash).unwrap();
        assert_eq!(
            settle(&mut rt),
            if step == "finish" {
                SetupState::Succeeded
            } else {
                SetupState::Failed
            }
        );
    }
    assert_eq!(fs::read(cwd.join("data/effects")).unwrap(), b"x");
    let hash = rt.setup_binding(id, "hold").unwrap();
    rt.begin_selected_setup(id, "hold", &hash).unwrap();
    assert_eq!(rt.advance_selected_setup(), SetupState::Pending);
    std::thread::sleep(std::time::Duration::from_millis(250));
    rt.shutdown().unwrap();
    assert!(rt.cancel_selected_setup().is_err());
}
