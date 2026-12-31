use lasso_native::runtime::{ReleaseAction, Request, Runtime, RuntimeAction, inbox, metrics};
use lasso_state::{Change, Error};
use serde_json::json;
use std::{fs, path::Path};

#[test]
fn generated_fresh_state_is_read_only_even_under_direct_core_calls() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let services = dir.path().join("catalog");
    let custodian = Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-custodian{}",
        std::env::consts::EXE_SUFFIX
    ));
    fs::create_dir_all(services.join("demo")).unwrap();
    fs::write(
        services.join("demo/service.json"),
        json!({"id":"demo","name":"Demo","executable":custodian}).to_string(),
    )
    .unwrap();
    let ws = lasso_state::create_broker_workspace_with(&root, |ws| {
        Ok(vec![
            Change::put(
                inbox::KEY,
                inbox::fresh_inbox_document(ws).map_err(|_| Error::Corrupt)?,
            ),
            Change::put(
                metrics::KEY,
                metrics::fresh_metrics_document(ws).map_err(|_| Error::Corrupt)?,
            ),
        ])
    })
    .unwrap();
    let file = root.join(".service-lasso/native-state/state.json");
    let before = fs::read(&file).unwrap();
    drop(ws);
    assert!(Runtime::open(&root, &services, &custodian).is_err());
    let mut rt = Runtime::open_broker(&root, &services, &custodian, None).unwrap();
    rt.apply_startup().unwrap();
    assert!(rt.metrics_pristine());
    let rev = rt.revision();
    for result in [
        rt.restore_release(rev, "demo"),
        rt.apply_release_with_force(rev, "demo", ReleaseAction::Install, true, true),
        rt.apply_release(rev, "demo", ReleaseAction::Check, true),
    ] {
        assert_eq!(
            result.unwrap_err().to_string(),
            "protected Broker initialization required"
        );
    }
    for action in ["configure", "install", "start", "restart", "update"] {
        let r = Request {
            action: action.into(),
            service_id: Some("demo".into()),
            offline: true,
            generation: Some(rev),
        };
        assert!(rt.dispatch(r).is_err());
    }
    for action in [
        RuntimeAction::Reload,
        RuntimeAction::StartAll,
        RuntimeAction::SetAutostart(true),
    ] {
        assert!(rt.apply_runtime(rev, action, &[]).is_err());
    }
    rt.apply_runtime(rev, RuntimeAction::StopAll, &[]).unwrap();
    assert_eq!(rt.retire_expired_operations().unwrap(), 0);
    assert_eq!(rt.revision(), rev);
    assert!(rt.metrics_pristine());
    assert!(!rt.running("demo"));
    rt.shutdown().unwrap();
    drop(rt);
    assert_eq!(fs::read(&file).unwrap(), before);
    let mut rt = Runtime::open_broker(&root, &services, &custodian, None).unwrap();
    assert!(rt.record_login(true).is_err());
    assert!(rt.metrics_pristine());
    drop(rt);
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn missing_metrics_marker_is_not_pristine() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let services = dir.path().join("catalog");
    let custodian = Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-custodian{}",
        std::env::consts::EXE_SUFFIX
    ));
    fs::create_dir_all(services.join("demo")).unwrap();
    fs::write(
        services.join("demo/service.json"),
        json!({"id":"demo","name":"Demo","executable":custodian}).to_string(),
    )
    .unwrap();
    drop(lasso_state::create_broker_workspace(&root).unwrap());
    let rt = Runtime::open_broker(&root, &services, &custodian, None).unwrap();
    assert!(!rt.metrics_pristine());
}
