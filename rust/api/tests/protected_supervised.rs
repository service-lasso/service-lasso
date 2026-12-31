//! Fresh protected setup remains pristine; supervised continuation needs enrollment.
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn gateway() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lasso-gateway"))
}
fn command(workspace: &Path, catalog: &Path) -> Command {
    let bin = gateway();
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
        .env("LASSO_BROKER_WORKSPACE", "1")
        .env(
            "SERVICE_LASSO_API_TOKEN",
            "owner-token-012345678901234567890123456789",
        )
        .env(
            "LASSO_OBSERVER_TOKEN",
            "reader-token-01234567890123456789012345678",
        )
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
#[test]
fn fresh_broker_clean_owner_is_pristine_and_supervised_fresh_refuses() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    let catalog = root.path().join("catalog");
    std::fs::create_dir(&catalog).unwrap();
    let setup = Command::new(gateway())
        .arg("--prepare-broker-workspace")
        .arg(&workspace)
        .output()
        .unwrap();
    assert!(setup.status.success());
    let state = workspace.join(".service-lasso/native-state/state.json");
    let pristine = std::fs::read(&state).unwrap();
    let locator = workspace.join(".service-lasso/native-instance.json");
    let names = || {
        let mut names = std::fs::read_dir(workspace.join(".service-lasso/native-state"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    let before_names = names();
    let mut refused = command(&workspace, &catalog)
        .env("LASSO_SUPERVISED_HTTP", "start-v1")
        .spawn()
        .unwrap();
    refused
        .stdin
        .as_mut()
        .unwrap()
        .write_all(&[1u8; 32])
        .unwrap();
    drop(refused.stdin.take());
    assert!(!refused.wait().unwrap().success());
    assert_eq!(std::fs::read(&state).unwrap(), pristine);
    assert!(!locator.exists());
    assert_eq!(names(), before_names);
    let mut owner = command(&workspace, &catalog).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(owner.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap()["event"],
        "ready"
    );
    drop(owner.stdin.take());
    assert!(owner.wait().unwrap().success());
    assert_eq!(std::fs::read(&state).unwrap(), pristine);
    assert!(!locator.exists());
}
