//! Real private validation mode must not become a runtime admission path.
use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};
fn validate(root: &Path, extra: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    command
        .args([
            root.join("workspace"),
            root.join("services"),
            root.join("custodian"),
            root.join("policy"),
        ])
        .arg("--validate-launch")
        .env_clear()
        .env(
            "SERVICE_LASSO_API_TOKEN",
            "profile-owner-000000000000000000000000000",
        )
        .env(
            "LASSO_OBSERVER_TOKEN",
            "profile-reader-00000000000000000000000000",
        )
        .envs(extra.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in ["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("profile validation started a runtime or exceeded deadline");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn private_profile_validation_reuses_roles_without_creating_a_workspace() {
    let root = tempfile::tempdir().unwrap();
    let accepted = validate(root.path(), &[]);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    assert!(accepted.stdout.is_empty());
    for extra in [
        vec![(
            "LASSO_MCP_READ_TOKEN",
            "profile-owner-000000000000000000000000000",
        )],
        vec![(
            "LASSO_MCP_AUDIT_TOKEN",
            "profile-reader-00000000000000000000000000",
        )],
        vec![("LASSO_BROWSER_SESSION_TTL_SECONDS", "0")],
        vec![("LASSO_WRITABLE_CATALOG", "invalid")],
        vec![("LASSO_VIEWER_INGRESS_PUBLIC_KEY", "invalid")],
        vec![("LASSO_BROKER_STATUS_TARGET", "http://127.0.0.1:1")],
    ] {
        let rejected = validate(root.path(), &extra);
        assert!(!rejected.status.success(), "{extra:?}");
        assert!(rejected.stdout.is_empty());
    }
    assert_eq!(
        std::fs::read_dir(root.path()).unwrap().count(),
        0,
        "validation must not create workspace, service, policy or custodian state"
    );
}
