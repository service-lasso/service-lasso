//! Combined #2440/#2507/#2451 proof; generated local targets only.
use lasso_native::runtime::{Request, RestartDoctorClaim, Runtime, inbox};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    net::TcpListener,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn call(rt: &mut Runtime, action: &str) -> Value {
    rt.dispatch(Request {
        action: action.into(),
        service_id: Some("api".into()),
        generation: Some(rt.revision()),
        offline: true,
    })
    .unwrap()
}
#[test]
fn actual_range_fallback_and_preferred_now_free_restart_keep_render_and_listener() {
    range_case(false, None, false);
}
#[test]
fn endpoint_dependent_existing_render_is_refused_without_reconciliation_authority() {
    range_case(true, None, false);
}
#[test]
#[ignore = "requires exact pinned previous offline reader"]
fn actual_offline_readers_preserve_prepared_and_completed_custody() {
    range_case(false, Some(false), false);
    range_case(false, Some(true), false);
}
fn prepared_pause(phase: &str) {
    assert_ne!(
        phase, "restart_doctor_prepared",
        "controlled parent admission"
    );
}
fn tree(root: &Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut result = std::collections::BTreeMap::new();
    for e in fs::read_dir(root).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            result.extend(tree(&p));
        } else {
            result.insert(p.clone(), fs::read(p).unwrap());
        }
    }
    result
}
fn inspect(root: &Path, old: bool, allowed: bool) {
    let binary = if old {
        std::path::PathBuf::from(std::env::var_os("RESTART_PREVIOUS_OFFLINE_READER").unwrap())
    } else {
        std::path::PathBuf::from(env!("CARGO_BIN_EXE_lasso-gateway"))
    };
    let digest = || format!("{:x}", Sha256::digest(fs::read(&binary).unwrap()));
    if old {
        assert_eq!(
            digest(),
            std::env::var("RESTART_PREVIOUS_OFFLINE_READER_SHA256").unwrap()
        );
    }
    let before = tree(root);
    let result = Command::new(&binary)
        .env_clear()
        .env("PATH", "")
        .arg("--inspect-journals")
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(tree(root), before);
    assert_eq!(result.status.success(), allowed, "{result:?}");
    if allowed {
        let row: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(row["selectionAuthorized"], false);
        assert_eq!(row["scope"], "operator-workflow-v1");
        assert!(result.stderr.is_empty());
    } else {
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains("workspace journal refused"));
    }
    if old {
        assert_eq!(
            digest(),
            std::env::var("RESTART_PREVIOUS_OFFLINE_READER_SHA256").unwrap()
        );
    }
}
#[test]
fn changed_owned_render_after_admission_retains_original_live_owner() {
    range_case(false, None, true);
}
fn range_case(endpoint_dependent: bool, offline: Option<bool>, render_edit: bool) {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("workspace");
    let catalog = d.path().join("catalog");
    let service = catalog.join("api");
    fs::create_dir_all(&service).unwrap();
    let mut ws = lasso_state::create_private_workspace(&root).unwrap();
    ws.commit(
        0,
        vec![lasso_state::Change::put(
            inbox::KEY,
            inbox::fresh_inbox_document(&ws).unwrap(),
        )],
    )
    .unwrap();
    drop(ws);
    let (held, spare) = (0..100)
        .find_map(|_| {
            let first = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = first.local_addr().unwrap().port();
            if port <= 1024 {
                return None;
            };
            TcpListener::bind(("127.0.0.1", port - 1))
                .ok()
                .map(|second| (first, second))
        })
        .unwrap();
    let preferred = held.local_addr().unwrap().port();
    let fallback = preferred - 1;
    drop(spare);
    let bin = Path::new(env!("CARGO_BIN_EXE_lasso-gateway"))
        .parent()
        .unwrap();
    let tool = |n: &str| bin.join(format!("lasso-process-{n}{}", std::env::consts::EXE_SUFFIX));
    let source = d.path().join("doctor.rs");
    fs::write(
        &source,
        include_str!("../../core/tests/fixtures/doctor_program.rs"),
    )
    .unwrap();
    let doctor = d.path().join("doctor");
    assert!(
        Command::new("rustc")
            .args(["--edition=2024", "-o"])
            .arg(&doctor)
            .arg(source)
            .status()
            .unwrap()
            .success()
    );
    let manifest = json!({"id":"api","name":"Range doctor","executable":tool("fixture"),
        "endpoints":[{"id":"control","kind":"network","direction":"inbound","label":"Control","exposure":"local","bind":"127.0.0.1","transport":"tcp","protocol":"tcp","port":{"strategy":"preferred","default":preferred,"range":{"start":fallback,"end":preferred}}}],
        "env":{"LISTEN":"${endpoint.control.bind}:${endpoint.control.port}"},
        "commandline":{"default":"leaf ${LISTEN}"},"healthchecks":[{"type":"tcp","port":"${endpoint.control.port}"}],
        "config":{"files":[{"path":"runtime/assigned","content":if endpoint_dependent {"${LISTEN}"} else {"unchanged-owned-content"}}]},
        "doctor":{"enabled":true,"steps":[{"name":"actual","command":doctor,"args":["success"],"timeoutSeconds":1,"failurePolicy":"block"}]}});
    let file = service.join("service.json");
    fs::write(&file, manifest.to_string()).unwrap();
    let original = fs::read(&file).unwrap();
    if offline.is_some() {
        drop(
            lasso_workflows::automation::Engine::open(
                &root.join(".service-lasso/native-state/workflows"),
            )
            .unwrap(),
        );
        inspect(&root, true, true);
        inspect(&root, false, true);
        inspect_v2(&root);
        inspect_earlier_v2(&root, true);
    }
    let mut rt = Runtime::open(&root, &catalog, &tool("custodian")).unwrap();
    call(&mut rt, "configure");
    assert!(
        rt.dispatch(Request {
            action: "start".into(),
            service_id: Some("api".into()),
            generation: Some(rt.revision()),
            offline: true
        })
        .is_err()
    );
    let mut held = Some(held);
    let mut prior = None;
    for (n, expected) in [(1, fallback), (2, fallback), (3, preferred)] {
        if n == 3 {
            drop(held.take());
        }
        let binding = rt.restart_doctor_binding("api").unwrap();
        let claim = RestartDoctorClaim {
            operation_id: format!("restart-doctor-operation-{n:032x}"),
            plan_id: format!("restart-doctor-plan-{n:032x}"),
            definition_revision: rt.inventory.digest.clone(),
            generation: rt.revision(),
            epoch: 1,
            expires_at: (chrono::Utc::now() + chrono::Duration::seconds(60))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        };
        if offline == Some(false) {
            rt.observe(prepared_pause);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _ = rt.begin_restart_doctor(
                        "api",
                        &binding,
                        &hash(&format!("key{n}")),
                        &hash("actor"),
                        &hash("request"),
                        claim.clone(),
                        &|| true,
                    );
                }))
                .is_err()
            );
            drop(rt);
            inspect(&root, true, false);
            inspect(&root, false, false);
            inspect_v2(&root);
            inspect_earlier_v2(&root, false);
            doctors(&root, false);
            println!(
                "restart_offline_case={}",
                json!({"completed":false,"previousControl":true,"minimumReaderFenced":true,"currentInspectorFenced":true,"custodyPreserved":true,"selectionAuthorized":false})
            );
            return;
        }
        let mut run = rt
            .begin_restart_doctor(
                "api",
                &binding,
                &hash(&format!("key{n}")),
                &hash("actor"),
                &hash("request"),
                claim,
                &|| true,
            )
            .unwrap();
        let edited = root
            .join(".service-lasso/native-state/services/run/api")
            .join(&rt.inventory.digest)
            .join("runtime/assigned");
        if render_edit && n == 2 {
            fs::write(&edited, "deliberate operator edit").unwrap();
        }
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(result) = rt.poll_restart_doctor(&mut run, 1, &|| true).unwrap() {
                if endpoint_dependent {
                    assert_eq!(n, 1);
                    assert_eq!(result.status, "failed");
                    assert!(!rt.running("api"));
                    let assigned = root
                        .join(".service-lasso/native-state/services/run/api")
                        .join(&rt.inventory.digest)
                        .join("runtime/assigned");
                    assert_eq!(
                        fs::read_to_string(assigned).unwrap(),
                        format!("127.0.0.1:{preferred}")
                    );
                    assert_eq!(fs::read(&file).unwrap(), original);
                    assert_eq!(
                        fs::read_to_string(service.join("invocations"))
                            .unwrap()
                            .lines()
                            .count(),
                        1
                    );
                    rt.shutdown().unwrap();
                    println!(
                        "restart_range_refusal={}",
                        json!({"generatedRewriteRefused":true,"doctorInvocations":1,"replacementLaunched":false,"sourceUnchanged":true,"priorRenderedBytesPreserved":true})
                    );
                    return;
                }
                if render_edit && n == 2 {
                    assert_eq!(result.status, "failed");
                    let current = call(&mut rt, "status");
                    assert_eq!(current["running"], true);
                    assert_eq!(current["pid"].as_u64(), prior);
                    assert_eq!(
                        fs::read_to_string(&edited).unwrap(),
                        "deliberate operator edit"
                    );
                    assert_eq!(fs::read(&file).unwrap(), original);
                    assert_eq!(
                        fs::read_to_string(service.join("invocations"))
                            .unwrap()
                            .lines()
                            .count(),
                        2
                    );
                    rt.shutdown().unwrap();
                    println!(
                        "restart_range_edit_refusal={}",
                        json!({"originalOwnerRetained":true,"replacementLaunched":false,"doctorInvocations":2,"deliberateEditPreserved":true,"sourceUnchanged":true})
                    );
                    return;
                }
                assert_eq!(result.status, "succeeded");
                break;
            }
            assert!(Instant::now() < end);
            thread::sleep(Duration::from_millis(10));
        }
        let status = call(&mut rt, "status");
        assert_eq!(status["healthy"], true);
        let pid = status["pid"].as_u64().unwrap();
        assert_ne!(prior, Some(pid));
        prior = Some(pid);
        assert!(std::net::TcpStream::connect(("127.0.0.1", expected)).is_ok());
        let assigned = root
            .join(".service-lasso/native-state/services/run/api")
            .join(&rt.inventory.digest)
            .join("runtime/assigned");
        assert_eq!(
            fs::read_to_string(assigned).unwrap(),
            "unchanged-owned-content"
        );
        assert_eq!(rt.config_drift("api").unwrap()["summary"]["drifted"], 0);
        let before = fs::read(root.join(".service-lasso/native-state/state.json")).unwrap();
        let q = lasso_api::Query {
            epoch: 1,
            revision: rt.revision(),
            request_id: "range-read".into(),
            role: lasso_api::Role::Admin,
            method: "GET".into(),
            target: "/api/operator/runtime".into(),
            body: json!({}),
            services: vec![],
            audit: vec![],
            digest: rt.inventory.digest.clone(),
            binding: "generated".into(),
        };
        let fleet = lasso_api::fleet::runtime_source(&rt, &q).unwrap();
        let public =
            lasso_api::fleet::runtime_availability(&fleet, true, lasso_api::Role::Admin).unwrap();
        for value in [fleet, public] {
            let text = value.to_string();
            for key in ["\"port\"", "\"address\"", "\"endpoints\"", "127.0.0.1"] {
                assert!(!text.contains(key));
            }
        }
        assert_eq!(
            fs::read(root.join(".service-lasso/native-state/state.json")).unwrap(),
            before
        );
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(
            fs::read_to_string(service.join("invocations"))
                .unwrap()
                .lines()
                .count(),
            n as usize
        );
        if !render_edit {
            println!(
                "restart_range_case={}",
                json!({"case":n,"selected":expected,"fallback":expected==fallback,"renderVerified":true,"healthy":true,"ownedPortVerified":true,"fleetAddressAbsent":true,"sourceUnchanged":true})
            );
        }
        if offline == Some(true) {
            rt.shutdown().unwrap();
            drop(rt);
            inspect(&root, true, false);
            inspect(&root, false, false);
            inspect_v2(&root);
            inspect_earlier_v2(&root, false);
            doctors(&root, true);
            tamper_doctor(&root);
            println!(
                "restart_offline_case={}",
                json!({"completed":true,"previousControl":true,"minimumReaderFenced":true,"currentInspectorFenced":true,"custodyPreserved":true,"selectionAuthorized":false})
            );
            return;
        }
    }
    rt.shutdown().unwrap();
}

fn doctors(root: &Path, allowed: bool) {
    probe_doctors(
        root,
        allowed,
        Path::new(env!("CARGO_BIN_EXE_lasso-gateway")),
    );
    if let Some(file) = std::env::var_os("LASSO_TEST_PACKAGED_DOCTOR_READER") {
        let path = Path::new(&file);
        let pin = std::env::var("LASSO_TEST_PACKAGED_DOCTOR_SHA256").unwrap();
        let digest = || format!("{:x}", Sha256::digest(fs::read(path).unwrap()));
        assert!(path.is_absolute() && !path.is_symlink());
        assert_eq!(digest(), pin);
        probe_doctors(root, allowed, path);
        assert_eq!(digest(), pin);
    }
}
fn probe_doctors(root: &Path, allowed: bool, binary: &Path) {
    let before = tree(root);
    let output = Command::new(binary)
        .env_clear()
        .env("PATH", "")
        .arg("--inspect-settled-doctors")
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(tree(root), before);
    assert_eq!(output.status.success(), allowed, "{output:?}");
    if allowed {
        let state: Value =
            serde_json::from_slice(&before[&root.join(".service-lasso/native-state/state.json")])
                .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"scope":"operator-workflow-command-doctor-v3","generation":state["generation"],
              "minimumReaderVersion":2,"selectionAuthorized":false})
        );
        assert!(output.stderr.is_empty());
    } else {
        assert!(output.stdout.is_empty());
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains("journal refused") && !err.contains(root.to_str().unwrap()));
    }
}

fn tamper_doctor(root: &Path) {
    let state = root.join(".service-lasso/native-state");
    let files = [state.join("state.json"), state.join("accepted.json")];
    let original = files.each_ref().map(|path| fs::read(path).unwrap());
    for case in 0..7 {
        let mut v: Value = serde_json::from_slice(&original[0]).unwrap();
        let docs = &mut v["documents"];
        match case {
            0 => docs["doctor-runs-v1"] = json!({}),
            1 => docs["restart-doctor-v1"] = json!({}),
            2 => docs["lifecycle-v1"]["restart_doctor_epoch"] = json!(2),
            3 => v["minimumReaderVersion"] = json!(1),
            4 => v["generation"] = json!(1),
            5 | 6 => {
                let child = docs["doctor-runs-v1"]
                    .as_object_mut()
                    .unwrap()
                    .values_mut()
                    .next()
                    .unwrap();
                if case == 5 {
                    child["scope"] = json!("a".repeat(64));
                } else {
                    child["status"] = json!("unknown_after_crash");
                }
            }
            _ => unreachable!(),
        }
        for path in &files {
            fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
        }
        doctors(root, false);
    }
    for (path, bytes) in files.iter().zip(original) {
        fs::write(path, bytes).unwrap();
    }
    doctors(root, true);
}

// The historical v2 inspector reports command/workflow settlement, not Doctor
// settlement. Pin its executable to keep that distinction visible.
fn inspect_v2(root: &Path) {
    let path = std::path::PathBuf::from(std::env::var_os("RESTART_HISTORICAL_V2_READER").unwrap());
    let expected = std::env::var("RESTART_HISTORICAL_V2_READER_SHA256").unwrap();
    let digest = || format!("{:x}", Sha256::digest(fs::read(&path).unwrap()));
    assert!(path.is_absolute() && !path.is_symlink());
    assert_eq!(digest(), expected);
    let before = tree(root);
    let output = Command::new(&path)
        .env_clear()
        .env("PATH", "")
        .arg("--inspect-journals")
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(tree(root), before);
    assert!(output.status.success(), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["scope"], "operator-workflow-command-v2");
    assert_eq!(value["selectionAuthorized"], false);
    assert!(output.stderr.is_empty());
    assert_eq!(digest(), expected);
}

// The separately built earlier v2 decoder predates the minimum-reader field.
// Its refusal is distinct from the later retained v2 reader's Doctor omission.
fn inspect_earlier_v2(root: &Path, allowed: bool) {
    let path = std::path::PathBuf::from(std::env::var_os("RESTART_EARLIER_V2_READER").unwrap());
    let expected = std::env::var("RESTART_EARLIER_V2_READER_SHA256").unwrap();
    let digest = || format!("{:x}", Sha256::digest(fs::read(&path).unwrap()));
    assert!(path.is_absolute() && !path.is_symlink());
    assert_eq!(digest(), expected);
    let before = tree(root);
    let output = Command::new(&path)
        .env_clear()
        .env("PATH", "")
        .arg("--inspect-journals")
        .arg(root)
        .output()
        .unwrap();
    assert_eq!(tree(root), before);
    assert_eq!(output.status.success(), allowed);
    if allowed {
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["scope"], "operator-workflow-command-v2");
        assert_eq!(value["selectionAuthorized"], false);
        assert!(output.stderr.is_empty());
    } else {
        assert!(output.stdout.is_empty());
    }
    assert_eq!(digest(), expected);
}
