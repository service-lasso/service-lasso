//! Supervised recovery requires exact parent material and a released worker guard.
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

fn command(workspace: &Path, catalog: &Path, mode: &str) -> Command {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_lasso-gateway"));
    let mut command = Command::new(&bin);
    command
        .args([
            workspace.to_path_buf(),
            catalog.to_path_buf(),
            bin.with_file_name(format!(
                "lasso-process-custodian{}",
                std::env::consts::EXE_SUFFIX
            )),
            bin.with_file_name(format!("lasso-api{}", std::env::consts::EXE_SUFFIX)),
        ])
        .env_clear()
        .env("PATH", "")
        .env(
            "SERVICE_LASSO_API_TOKEN",
            "owner-token-012345678901234567890123456789",
        )
        .env(
            "LASSO_OBSERVER_TOKEN",
            "reader-token-01234567890123456789012345678",
        )
        .env("LASSO_SUPERVISED_HTTP", mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in ["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
}
fn spawn(workspace: &Path, catalog: &Path, mode: &str, input: &[u8]) -> Child {
    let mut child = command(workspace, catalog, mode).spawn().unwrap();
    child.stdin.as_mut().unwrap().write_all(input).unwrap();
    child.stdin.as_mut().unwrap().flush().unwrap();
    child
}
fn ready(child: &mut Child) {
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap()["event"],
        "ready"
    );
}
#[test]
fn retained_supervisor_requires_matching_parent_and_worker_exit() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    drop(lasso_state::create_private_workspace(&workspace).unwrap());
    let catalog = root.path().join("catalog");
    std::fs::create_dir(&catalog).unwrap();
    let first = [1u8; 32];
    let second = [2u8; 32];
    let mut owner = spawn(&workspace, &catalog, "start-v1", &first);
    ready(&mut owner);
    owner.kill().unwrap();
    owner.wait().unwrap();
    let locator = workspace.join(".service-lasso/native-instance.json");
    let retained = std::fs::read(&locator).unwrap();
    let mut wrong = spawn(
        &workspace,
        &catalog,
        "resume-v1",
        &[second, [3u8; 32]].concat(),
    );
    drop(wrong.stdin.take());
    assert!(!wrong.wait().unwrap().success());
    assert_eq!(std::fs::read(&locator).unwrap(), retained);
    let snapshot: Value = serde_json::from_slice(
        &std::fs::read(workspace.join(".service-lasso/native-state/state.json")).unwrap(),
    )
    .unwrap();
    let binding = &snapshot["documents"]["native-worker-guard-v1"];
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match lasso_state::acquire_worker_guard(
            &workspace,
            binding["token"].as_str().unwrap(),
            binding["identity"].as_str().unwrap(),
        ) {
            Ok(held) => {
                drop(held);
                break;
            }
            Err(lasso_state::Error::Busy) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => panic!("worker guard did not release"),
        }
    }
    let mut resumed = spawn(&workspace, &catalog, "resume-v1", &[second, first].concat());
    ready(&mut resumed);
    drop(resumed.stdin.take());
    assert!(resumed.wait().unwrap().success());
    assert!(!locator.exists());
}
