//! A rejected gateway must not announce ready, launch desired services,
//! apply startup, consume an operation, or rewrite the rejected evidence.
use lasso_native::runtime::{Runtime, RuntimeAction};
use lasso_state::{Change, Workspace};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-gateway")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
fn launch(root: &Path, services: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    cmd.env_clear()
        .env("PATH", "")
        .env("SERVICE_LASSO_API_TOKEN", "a".repeat(64))
        .env("LASSO_OBSERVER_TOKEN", "b".repeat(64));
    for name in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    let mut child = cmd
        .arg(root)
        .arg(services)
        .arg(tool("custodian"))
        .arg(env!("CARGO_BIN_EXE_lasso-api"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("gateway failed to close")
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}
fn trial(desired: bool, workflow: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let services = dir.path().join("services");
    fs::create_dir_all(services.join("demo")).unwrap();
    fs::write(services.join("demo/service.json"),json!({"id":"demo","name":"Demo","executable":tool("fixture"),"args":["sleep"],"autostart":true}).to_string()).unwrap();
    let mut rt = Runtime::open(&root, &services, &tool("custodian")).unwrap();
    if !desired {
        rt.apply_runtime(rt.revision(), RuntimeAction::SetAutostart(true), &[])
            .unwrap();
    }
    rt.shutdown().unwrap();
    drop(rt);
    let mut ws = Workspace::open(&root).unwrap();
    let mut state = ws.read("lifecycle-v1").unwrap().unwrap();
    if desired {
        state["desired"] = json!(["demo"]);
        state["phase"] = json!("generation_committed");
    }
    let mut changes = vec![Change::put("lifecycle-v1", state)];
    let path = root.join(".service-lasso/native-state/workflows");
    drop(lasso_workflows::automation::Engine::open(&path).unwrap());
    let ledger = path.join("ledger.json");
    let bytes = br#"{"version":99,"runs":[]}"#;
    if workflow {
        fs::write(&ledger, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).unwrap();
        }
    } else {
        changes.push(Change::put(
            "operator-operations-v1",
            json!({"unsupported":{"never-print":"private"}}),
        ));
    }
    ws.commit(ws.generation().unwrap(), changes).unwrap();
    let before = serde_json::to_value(ws.snapshot().unwrap()).unwrap();
    drop(ws);
    let rejected = launch(&root, &services);
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty(), "must not emit ready");
    assert!(!String::from_utf8_lossy(&rejected.stderr).contains("never-print"));
    let mut ws = Workspace::open(&root).unwrap();
    assert_eq!(
        serde_json::to_value(ws.snapshot().unwrap()).unwrap(),
        before
    );
    if workflow {
        assert_eq!(fs::read(&ledger).unwrap(), bytes);
        fs::remove_file(ledger).unwrap();
    } else {
        ws.commit(
            ws.generation().unwrap(),
            vec![Change::delete("operator-operations-v1")],
        )
        .unwrap();
    }
    drop(ws);
    let accepted = launch(&root, &services);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    let event: Value = serde_json::from_slice(&accepted.stdout).unwrap();
    assert_eq!(event["event"], "ready");
    let state = Workspace::open(&root)
        .unwrap()
        .read("lifecycle-v1")
        .unwrap()
        .unwrap();
    assert_eq!(state["launches"]["demo"], 1);
    assert_eq!(state["owners"], json!({}));
}
#[test]
fn incompatible_journals_precede_ready_and_autostart() {
    trial(false, false);
    trial(false, true);
}
#[test]
fn incompatible_journals_precede_desired_recovery() {
    trial(true, false);
    trial(true, true);
}
