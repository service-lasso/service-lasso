//! Actual private worker holds the generation guard through transport exit.
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
};

#[test]
fn worker_holds_exact_guard_until_exit() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    let ws = lasso_state::create_private_workspace(&workspace).unwrap();
    let token = "a".repeat(64);
    let identity = ws.create_worker_guard(&token).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_lasso-api"))
        .arg("1")
        .env("LASSO_PRIVATE_GUARD_ROOT", &workspace)
        .env("LASSO_PRIVATE_GUARD_TOKEN", &token)
        .env("LASSO_PRIVATE_GUARD_ID", &identity)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let ready: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ready["guard"], identity);
    assert!(matches!(
        lasso_state::acquire_worker_guard(&workspace, &token, &identity),
        Err(lasso_state::Error::Busy)
    ));
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    assert!(lasso_state::acquire_worker_guard(&workspace, &token, &identity).is_ok());
}
