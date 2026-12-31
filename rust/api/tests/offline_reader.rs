//! Exercise the installed entrypoint without service credentials or a worker.
use lasso_state::{Change, Workspace};
use lasso_workflows::automation::Engine;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            out.extend(tree(&p));
            out.insert(p, vec![]);
        } else {
            out.insert(p.clone(), fs::read(p).unwrap());
        }
    }
    out
}
fn probe(root: &Path, generation: Option<u64>) {
    check_with_owner(root, generation, || ());
}
fn check_with_owner<T>(root: &Path, generation: Option<u64>, acquire: impl FnOnce() -> T) {
    // Windows denies reads through a second handle while the range is locked.
    let before = tree(root);
    let owner = acquire();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"));
    cmd.env_clear().env("PATH", "");
    for name in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    let output = cmd.arg("--inspect-journals").arg(root).output().unwrap();
    drop(owner);
    assert_eq!(tree(root), before);
    assert_eq!(output.status.success(), generation.is_some(), "{output:?}");
    if let Some(n) = generation {
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"generation":n,"scope":"operator-workflow-v1","selectionAuthorized":false})
        );
        assert!(output.stderr.is_empty());
    } else {
        assert!(output.stdout.is_empty());
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(!message.contains("private-test") && !message.contains(root.to_str().unwrap()));
    }
}
fn private(p: &Path, bytes: &[u8]) {
    fs::write(p, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o600)).unwrap();
    }
}
#[test]
fn refuses_incomplete_or_owned_journals_without_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let mut ws = lasso_state::create_private_workspace(&root).unwrap();
    let n = ws
        .commit(0, vec![Change::put("operator-operations-v1", json!({}))])
        .unwrap();
    let state = root.join(".service-lasso/native-state");
    let wf = state.join("workflows");
    drop(ws);
    probe(&root, None);
    // Create the initial workflow files before either byte-for-byte check.
    drop(Engine::open(&wf).unwrap());
    check_with_owner(&root, None, || Engine::open(&wf).unwrap());
    check_with_owner(&root, None, || Workspace::open(&root).unwrap());
    probe(&root, Some(n));
    for p in [
        state.join("lease"),
        state.join("accepted.json"),
        state.join("state.json"),
        wf.join("owner.lock"),
    ] {
        // Restore the original identity and ACL before testing the next refusal.
        let saved = dir.path().join("held");
        fs::rename(&p, &saved).unwrap();
        probe(&root, None);
        fs::rename(&saved, &p).unwrap();
        probe(&root, Some(n));
    }
    for p in [
        state.join("journal.json"),
        state.join("accepted.tmp"),
        state.join("candidate.json"),
        wf.join("ledger.next"),
    ] {
        private(&p, b"private-test");
        probe(&root, None);
        fs::remove_file(p).unwrap();
    }
    let ledger = wf.join("ledger.json");
    private(&ledger, br#"{"version":99,"runs":[]}"#);
    probe(&root, None);
    private(&ledger, br#"{"version":1,"runs":[]}"#);
    probe(&root, Some(n));
    let accepted = state.join("accepted.json");
    let old = fs::read(&accepted).unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    let latest = ws
        .commit(n, vec![Change::put("marker", json!(true))])
        .unwrap();
    drop(ws);
    let new = fs::read(&accepted).unwrap();
    private(&accepted, &old);
    probe(&root, None);
    private(&accepted, &new);
    probe(&root, Some(latest));
}
#[test]
fn refuses_unsettled_or_incompatible_setup_roots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    drop(Engine::open(&root.join(".service-lasso/native-state/workflows")).unwrap());
    let at = "2026-12-26T00:00:00Z";
    let mut op = json!({"operationId":format!("mcp-operation-{}","0".repeat(32)),"actionId":"setup_step_run","serviceId":"demo","targets":["demo"],"status":"failed","phase":"failed","outcome":"failed","correlationId":"a".repeat(32),"createdAt":at,"updatedAt":at,"expiresAt":at,"cancellationSupported":false});
    for (status, phase, outcome, ok) in [
        ("failed", "failed", Some("failed"), true),
        ("running", "preflight", None, false),
        (
            "unknown_after_crash",
            "unknown_after_crash",
            Some("unknown_after_crash"),
            false,
        ),
        ("private-test", "private-test", None, false),
    ] {
        op["status"] = json!(status);
        op["phase"] = json!(phase);
        op["outcome"] = json!(outcome);
        let record = json!({"binding":format!("slrc_{}","a".repeat(64)),"fingerprint":"b".repeat(64),"confirmed_targets":["demo"],"operation":op});
        let mut ws = Workspace::open(&root).unwrap();
        let n = ws
            .commit(
                ws.generation().unwrap(),
                vec![Change::put(
                    "operator-operations-v1",
                    json!({("a".repeat(64)):record}),
                )],
            )
            .unwrap();
        drop(ws);
        probe(&root, ok.then_some(n));
    }
}

#[test]
fn linked_profile_is_explicit_and_refuses_restart_doctor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let mut ws = lasso_state::create_private_workspace(&root).unwrap();
    let generation = ws
        .commit(0, vec![Change::put("marker", json!(true))])
        .unwrap();
    drop(ws);
    drop(Engine::open(&root.join(".service-lasso/native-state/workflows")).unwrap());
    let check = |expected: Option<u64>| {
        let before = tree(&root);
        let out = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"))
            .env_clear()
            .arg("--inspect-workflow-commands")
            .arg(&root)
            .output()
            .unwrap();
        assert_eq!(tree(&root), before);
        assert_eq!(out.status.success(), expected.is_some());
        if let Some(n) = expected {
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                json!({"generation":n,"scope":"operator-workflow-command-v2","selectionAuthorized":false})
            );
        } else {
            assert!(out.stdout.is_empty());
        }
    };
    check(Some(generation));
    let mut ws = Workspace::open(&root).unwrap();
    ws.commit(
        generation,
        vec![Change::put("restart-doctor-v1", json!({}))],
    )
    .unwrap();
    drop(ws);
    check(None);
    probe(&root, None);
}

#[test]
#[ignore = "requires the actual pinned historical v2 gateway"]
fn historical_v2_and_explicit_profile_agree_on_legacy_settled_state() {
    use sha2::{Digest, Sha256};
    let prior = std::env::var_os("LASSO_HISTORICAL_V2_GATEWAY").expect("historical gateway");
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(&prior).unwrap())),
        "74682712fd921a854b237e5e10379418407413295f6c1b1fcb57cee5903d7d39"
    );
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let mut ws = lasso_state::create_private_workspace(&root).unwrap();
    let n = ws
        .commit(0, vec![Change::put("marker", json!(true))])
        .unwrap();
    drop(ws);
    drop(Engine::open(&root.join(".service-lasso/native-state/workflows")).unwrap());
    let before = tree(&root);
    for (binary, flag) in [
        (PathBuf::from(prior), "--inspect-journals"),
        (
            PathBuf::from(env!("CARGO_BIN_EXE_lasso-gateway")),
            "--inspect-workflow-commands",
        ),
    ] {
        let out = Command::new(binary)
            .env_clear()
            .arg(flag)
            .arg(&root)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            json!({"generation":n,"scope":"operator-workflow-command-v2","selectionAuthorized":false})
        );
        assert_eq!(tree(&root), before);
    }
}

#[test]
fn standalone_doctor_phases_require_settlement_without_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("work");
    let ws = lasso_state::create_private_workspace(&root).unwrap();
    drop(Engine::open(&root.join(".service-lasso/native-state/workflows")).unwrap());
    drop(ws);
    let mut generation = 0;
    for phase in [
        "prepared",
        "running",
        "unknown_after_crash",
        "private-test",
        "succeeded",
    ] {
        let mut ws = Workspace::open(&root).unwrap();
        let stamp = "2026-12-26T01:02:03.000Z";
        let row = json!({"serviceId":"api","scope":"a".repeat(64),"binding":format!("doctor-{}","b".repeat(64)),
        "at":stamp,"finishedAt":stamp,"stepCount":1,"completedSteps":u64::from(phase=="succeeded"),
        "failedSteps":0,"timedOutSteps":0,"blocked":false,"status":phase});
        generation = ws
            .commit(
                generation,
                vec![Change::put("doctor-runs-v1", json!({("c".repeat(64)):row}))],
            )
            .unwrap();
        drop(ws);
        probe(&root, Some(generation));
        doctor_profile(&root, (phase == "succeeded").then_some(generation));
    }
}

fn doctor_profile(root: &Path, generation: Option<u64>) {
    let before = tree(root);
    let output = Command::new(env!("CARGO_BIN_EXE_lasso-gateway"))
        .env_clear()
        .env("PATH", "")
        .arg("--inspect-settled-doctors")
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(tree(root), before);
    assert_eq!(output.status.success(), generation.is_some(), "{output:?}");
    if let Some(n) = generation {
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"generation":n,"scope":"operator-workflow-command-doctor-v3","minimumReaderVersion":1,"selectionAuthorized":false})
        );
    } else {
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn command_journal_uses_seal_and_refuses_unsettled_rows() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("work");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    drop(Engine::open(&root.join(".service-lasso/native-state/workflows")).unwrap());
    for (outcome, seal_valid, accepted) in [
        ("exited", true, true),
        ("claimed", true, false),
        ("exited", false, false),
    ] {
        let terminal = outcome == "exited";
        let row = json!({"service":"api","action":"run","owner":"a".repeat(64),"binding":"b".repeat(64),"outcome":outcome,"exit_code": if terminal {Some(0)} else {None},"started": if terminal {Some(1)} else {None},"finished": if terminal {Some(2)} else {None},"elapsed": if terminal {Some(1)} else {None}});
        let document = json!({("c".repeat(64)):row});
        let seal = if seal_valid {
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&document).unwrap())
            )
        } else {
            "d".repeat(64)
        };
        let mut ws = Workspace::open(&root).unwrap();
        let n = ws
            .commit(
                ws.generation().unwrap(),
                vec![
                    Change::put("lifecycle-v1", json!({"actionsEpoch":seal,"root":"/catalog","digest":"","desired":[],"installed":{},"phase":"idle","pending":null,"attempts":{}})),
                    Change::put("command-runs-v1", document),
                ],
            )
            .unwrap();
        drop(ws);
        doctor_profile(&root, accepted.then_some(n));
    }
}

#[test]
fn unintegrated_cooperative_command_coverage_is_refused() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("work");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    drop(Engine::open(&root.join(".service-lasso/native-state/workflows")).unwrap());
    let document = json!({"version":2,"rows":{},"coverage":{"epoch":"a".repeat(64),"claims":[]}});
    let seal = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&document).unwrap())
    );
    let mut ws = Workspace::open(&root).unwrap();
    ws.commit(0, vec![Change::put("lifecycle-v1", json!({"actionsEpoch":seal,"root":"/catalog","digest":"","desired":[],"installed":{},"phase":"idle","pending":null,"attempts":{}})), Change::put("command-runs-v1", document)]).unwrap();
    drop(ws);
    doctor_profile(&root, None);
}
