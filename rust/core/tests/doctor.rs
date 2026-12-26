use lasso_native::runtime::{DoctorRun, Runtime};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};
fn program() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let root = tempfile::tempdir().unwrap().keep();
        let source = root.join("doctor-fixture.rs");
        fs::write(&source, include_str!("fixtures/doctor_program.rs")).unwrap();
        let binary = root.join(format!("doctor-fixture{}", std::env::consts::EXE_SUFFIX));
        assert!(
            Command::new("rustc")
                .args(["--edition=2024", "-o"])
                .arg(&binary)
                .arg(source)
                .status()
                .unwrap()
                .success()
        );
        binary
    })
}
struct Fixture {
    _root: tempfile::TempDir,
    workspace: PathBuf,
    catalog: PathBuf,
    service: PathBuf,
    custodian: PathBuf,
}
impl Fixture {
    fn new(steps: Value) -> Self {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let catalog = root.path().join("catalog");
        let service = catalog.join("fixture");
        fs::create_dir_all(&service).unwrap();
        fs::write(service.join("service.json"),json!({"id":"fixture","name":"Fixture","executable":program(),"doctor":{"enabled":true,"steps":steps}}).to_string()).unwrap();
        let custodian = Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
            "lasso-process-custodian{}",
            std::env::consts::EXE_SUFFIX
        ));
        Self {
            _root: root,
            workspace,
            catalog,
            service,
            custodian,
        }
    }
    fn open(&self) -> Runtime {
        Runtime::open(&self.workspace, &self.catalog, &self.custodian).unwrap()
    }
    fn count(&self) -> usize {
        fs::read_to_string(self.service.join("invocations"))
            .unwrap_or_default()
            .lines()
            .count()
    }
}
fn step(mode: &str, policy: &str) -> Value {
    json!({"name":mode,"command":program(),"args":[mode],"failurePolicy":policy,"timeoutSeconds":2})
}
fn begin(runtime: &mut Runtime) -> DoctorRun {
    let binding = runtime.doctor_binding("fixture").unwrap();
    runtime
        .begin_doctor(
            runtime.revision(),
            "fixture",
            &binding,
            &"a".repeat(64),
            &"b".repeat(64),
        )
        .unwrap()
}
fn begin_operation(runtime: &mut Runtime) -> DoctorRun {
    let binding = runtime.doctor_binding("fixture").unwrap();
    let generation = runtime.revision();
    let claim = lasso_native::runtime::DoctorClaim {
        request: "c".repeat(64),
        plan_id: format!("doctor-plan-{}", "d".repeat(32)),
        operation_id: format!("doctor-operation-{}", "e".repeat(32)),
        correlation_id: "f".repeat(32),
        definition_revision: runtime.inventory.digest.clone(),
        generation,
        epoch: 1,
        expires_at: (chrono::Utc::now() + chrono::TimeDelta::days(1))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    runtime
        .begin_doctor_operation(
            generation,
            "fixture",
            &binding,
            &"a".repeat(64),
            &"b".repeat(64),
            claim,
        )
        .unwrap()
}
fn finish(runtime: &mut Runtime, run: &mut DoctorRun) -> lasso_native::runtime::DoctorResult {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(result) = runtime.poll_doctor(run).unwrap() {
            return result;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn actual_native_success_and_failure_policies_are_durable_and_private() {
    for (policy, status, count, blocked) in [
        ("block", "failed", 1, true),
        ("warn", "succeeded", 2, false),
        ("continue", "succeeded", 2, false),
    ] {
        let fixture = Fixture::new(json!([step("failure", policy), step("success", "block")]));
        let mut runtime = fixture.open();
        let mut run = begin(&mut runtime);
        let result = finish(&mut runtime, &mut run);
        assert_eq!(result.status, status);
        assert_eq!(result.blocked, blocked);
        assert_eq!(result.failed_steps, 1);
        assert_eq!(fixture.count(), count);
        let history = runtime.recovery_history("fixture");
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["kind"], "doctor");
        assert_eq!(history[0]["stepSummary"]["total"], count);
        assert_eq!(history[0]["stepSummary"]["failed"], 1);
        assert_eq!(history[0]["ok"], status == "succeeded");
        let text = serde_json::to_string(&result).unwrap();
        assert!(!text.contains("PRIVATE") && !text.contains("doctor-fixture"));
        assert!(
            runtime
                .begin_doctor(
                    runtime.revision(),
                    "fixture",
                    &result.binding,
                    &"a".repeat(64),
                    &"b".repeat(64)
                )
                .is_err()
        );
        runtime.shutdown().unwrap();
        drop(runtime);
        let mut reopened = fixture.open();
        assert_eq!(
            reopened
                .doctor_result(&"a".repeat(64), &"b".repeat(64))
                .unwrap()
                .unwrap()
                .status,
            status
        );
        assert_eq!(fixture.count(), count);
        reopened.shutdown().unwrap();
    }
}
#[test]
fn cancellation_and_timeout_confirm_cleanup_without_reporting_success() {
    for cancel in [true, false] {
        use std::net::{TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let mut declaration = step("tree", "block");
        declaration["env"] = json!({"DOCTOR_TEST_ADDRESS":address.to_string()});
        let fixture = Fixture::new(json!([declaration]));
        let mut runtime = fixture.open();
        let mut run = begin(&mut runtime);
        assert!(runtime.poll_doctor(&mut run).unwrap().is_none());
        let end = Instant::now() + Duration::from_secs(3);
        while TcpStream::connect(address).is_err() {
            assert!(Instant::now() < end);
            thread::sleep(Duration::from_millis(10));
        }
        if cancel {
            run.request_cancel();
        }
        let result = finish(&mut runtime, &mut run);
        assert_eq!(result.status, if cancel { "cancelled" } else { "failed" });
        assert_eq!(result.timed_out_steps, u64::from(!cancel));
        assert_eq!(fixture.count(), 1);
        assert!(
            TcpStream::connect(address).is_err(),
            "confirmed terminal result requires descendant listener teardown"
        );
        drop(TcpListener::bind(address).unwrap());
        runtime.shutdown().unwrap();
    }
}

#[test]
fn changed_native_program_and_unsupported_inputs_refuse_before_launch() {
    let fixture = Fixture::new(json!([step("success", "block")]));
    let copied = fixture.service.join("bound-program");
    fs::copy(program(), &copied).unwrap();
    let path = fixture.service.join("service.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["doctor"]["steps"][0]["command"] = json!(copied);
    fs::write(&path, manifest.to_string()).unwrap();
    let mut runtime = fixture.open();
    let binding = runtime.doctor_binding("fixture").unwrap();
    use std::io::Write;
    fs::OpenOptions::new()
        .append(true)
        .open(&copied)
        .unwrap()
        .write_all(b"changed")
        .unwrap();
    assert!(
        runtime
            .begin_doctor(
                runtime.revision(),
                "fixture",
                &binding,
                &"a".repeat(64),
                &"b".repeat(64)
            )
            .is_err()
    );
    assert_eq!(fixture.count(), 0);
    runtime.shutdown().unwrap();
    drop(runtime);
    let original = manifest.clone();
    for unsupported in [
        json!({"cwd":"../outside"}),
        json!({"args":["input.txt"]}),
        json!({"timeoutSeconds":0}),
        json!({"callerCommand":"injected"}),
        json!({"failurePolicy":"ignore"}),
        json!({"timeoutSeconds":null}),
        json!({"failurePolicy":null}),
    ] {
        manifest = original.clone();
        for (key, value) in unsupported.as_object().unwrap() {
            manifest["doctor"]["steps"][0][key] = value.clone();
        }
        fs::write(&path, manifest.to_string()).unwrap();
        let mut runtime = fixture.open();
        assert!(runtime.doctor_binding("fixture").is_err());
        assert_eq!(fixture.count(), 0);
        runtime.shutdown().unwrap();
    }
    for field in ["enabled", "timeoutSeconds", "failurePolicy"] {
        manifest = original.clone();
        manifest["doctor"][field] = Value::Null;
        fs::write(&path, manifest.to_string()).unwrap();
        let mut runtime = fixture.open();
        assert!(runtime.doctor_binding("fixture").is_err());
        assert_eq!(fixture.count(), 0);
        runtime.shutdown().unwrap();
    }
}

#[test]
#[ignore = "requires explicit pinned previous reader binary"]
fn old_reader_writes_preserve_completed_and_unresolved_doctor_intent() {
    use sha2::{Digest, Sha256};
    use std::{io::BufReader, process::Stdio};
    let old = PathBuf::from(std::env::var_os("DOCTOR_PREVIOUS_READER").unwrap());
    assert!(old.is_absolute());
    let expected = std::env::var("DOCTOR_PREVIOUS_READER_SHA256").unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(&old).unwrap())),
        expected
    );
    let write_old = |fixture: &Fixture| {
        let before = {
            let ws = lasso_state::Workspace::open(&fixture.workspace).unwrap();
            ws.read("doctor-runs-v1").unwrap().unwrap()
        };
        let mut child = Command::new(&old)
            .arg("supervise")
            .arg(&fixture.workspace)
            .arg(&fixture.catalog)
            .arg(&fixture.custodian)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let ready: Value =
            serde_json::from_slice(&lasso_process::read_frame(&mut output).unwrap()).unwrap();
        assert_eq!(ready["ok"], true);
        lasso_process::write_frame(
            child.stdin.as_mut().unwrap(),
            &json!({"action":"stop","serviceId":"fixture","generation":ready["generation"]}),
        )
        .unwrap();
        let result: Value =
            serde_json::from_slice(&lasso_process::read_frame(&mut output).unwrap()).unwrap();
        assert_eq!(result["ok"], true);
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        let after = {
            let ws = lasso_state::Workspace::open(&fixture.workspace).unwrap();
            ws.read("doctor-runs-v1").unwrap().unwrap()
        };
        assert_eq!(before, after);
    };
    for complete in [true, false] {
        let fixture = Fixture::new(json!([step("success", "block")]));
        let mut runtime = fixture.open();
        let mut run = begin_operation(&mut runtime);
        if complete {
            assert_eq!(finish(&mut runtime, &mut run).status, "succeeded");
        }
        runtime.shutdown().unwrap();
        drop(runtime);
        drop(run);
        write_old(&fixture);
        let mut reopened = fixture.open();
        let record = reopened
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .unwrap();
        assert_eq!(
            record.status,
            if complete {
                "succeeded"
            } else {
                "unknown_after_crash"
            }
        );
        if !complete {
            assert!(reopened.recovery_history("fixture").is_null());
        }
        assert_eq!(fixture.count(), usize::from(complete));
        if complete {
            reopened.shutdown().unwrap();
        } else {
            assert!(reopened.doctor_binding("fixture").is_err());
            assert!(reopened.shutdown().is_err());
        }
        drop(reopened);
        write_old(&fixture);
        let reopened = fixture.open();
        assert_eq!(
            reopened
                .doctor_result(&"a".repeat(64), &"b".repeat(64))
                .unwrap()
                .unwrap()
                .status,
            if complete {
                "succeeded"
            } else {
                "unknown_after_crash"
            }
        );
        assert_eq!(fixture.count(), usize::from(complete));
    }
    // A retained test-owned controller proves that old/new readers neither adopt
    // nor terminate an unresolved live doctor tree from persisted metadata.
    use std::net::{TcpListener, TcpStream};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let mut declaration = step("tree", "block");
    declaration["timeoutSeconds"] = json!(15);
    declaration["env"] = json!({"DOCTOR_TEST_ADDRESS":address.to_string()});
    let fixture = Fixture::new(json!([declaration]));
    let mut runtime = fixture.open();
    let mut run = begin_operation(&mut runtime);
    assert!(runtime.poll_doctor(&mut run).unwrap().is_none());
    let end = Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(address).is_err() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
    drop(runtime);
    write_old(&fixture);
    let reopened = fixture.open();
    assert_eq!(
        reopened
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .unwrap()
            .status,
        "unknown_after_crash"
    );
    assert!(reopened.doctor_binding("fixture").is_err());
    assert!(TcpStream::connect(address).is_ok());
    drop(reopened);
    run.request_cancel();
    drop(run);
    let end = Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(address).is_ok() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
    write_old(&fixture);
    let reopened = fixture.open();
    assert_eq!(
        reopened
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .unwrap()
            .status,
        "unknown_after_crash"
    );
    assert!(reopened.doctor_binding("fixture").is_err());
    assert_eq!(fixture.count(), 1);
    drop(reopened);
}

static FAILED_STATE: OnceLock<PathBuf> = OnceLock::new();
static FINAL_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn fail_final_commit(phase: &str) {
    use std::sync::atomic::Ordering;
    if phase == "doctor_finalizing" {
        FINAL_ARMED.store(true, Ordering::SeqCst);
    }
    if phase == "doctor_persistence:CandidateSynced" && FINAL_ARMED.swap(false, Ordering::SeqCst) {
        fs::create_dir(FAILED_STATE.get().unwrap().join("journal.json")).unwrap();
    }
}
#[test]
fn real_failed_final_write_never_replays_uncommitted_success() {
    let fixture = Fixture::new(json!([step("success", "block")]));
    let mut runtime = fixture.open();
    let mut run = begin(&mut runtime);
    let state = fixture.workspace.join(".service-lasso/native-state");
    FAILED_STATE.set(state.clone()).unwrap();
    runtime.observe(fail_final_commit);
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match runtime.poll_doctor(&mut run) {
            Err(_) => break,
            Ok(None) => {
                assert!(Instant::now() < end);
                thread::sleep(Duration::from_millis(10));
            }
            Ok(Some(_)) => panic!("uncommitted terminal result escaped"),
        }
    }
    assert_eq!(fixture.count(), 1);
    assert!(
        !runtime
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .is_ok_and(|r| r.is_some_and(|r| r.status == "succeeded"))
    );
    assert!(runtime.poll_doctor(&mut run).is_err());
    assert!(runtime.doctor_binding("fixture").is_err());
    drop(run);
    drop(runtime);
    fs::remove_dir(state.join("journal.json")).unwrap();
    let reopened = fixture.open();
    assert_eq!(
        reopened
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .unwrap()
            .status,
        "unknown_after_crash"
    );
    assert!(reopened.doctor_binding("fixture").is_err());
    assert_eq!(fixture.count(), 1);
}

#[test]
fn terminal_record_and_total_workspace_capacity_are_reserved_before_admission() {
    for document_limit in [true, false] {
        let fixture = Fixture::new(json!([step("success", "block")]));
        let mut runtime = fixture.open();
        if document_limit {
            let mut run = begin(&mut runtime);
            finish(&mut runtime, &mut run);
        }
        runtime.shutdown().unwrap();
        drop(runtime);
        let mut workspace = lasso_state::Workspace::open(&fixture.workspace).unwrap();
        if document_limit {
            let mut ledger = workspace.read("doctor-runs-v1").unwrap().unwrap();
            let mut template = ledger.as_object().unwrap().values().next().unwrap().clone();
            template["serviceId"] = json!("f".repeat(128));
            for n in 0..128u64 {
                let key = format!("{n:064x}");
                ledger[&key] = template.clone();
                if serde_json::to_vec(&ledger).unwrap().len() > 65_536 {
                    ledger.as_object_mut().unwrap().remove(&key);
                    break;
                }
            }
            template["serviceId"] = json!("f");
            let final_key = "e".repeat(64);
            ledger[&final_key] = template;
            if serde_json::to_vec(&ledger).unwrap().len() > 65_536 {
                ledger.as_object_mut().unwrap().remove(&final_key);
            }
            assert!(
                ledger.as_object().unwrap().len() < 128,
                "exercise byte quota rather than record quota"
            );
            workspace
                .commit(
                    workspace.generation().unwrap(),
                    vec![lasso_state::Change::put("doctor-runs-v1", ledger)],
                )
                .unwrap();
        } else {
            let mut projected = workspace.snapshot().unwrap();
            projected.generation += 1;
            let mut chunks = vec!["x".repeat(2048); 120];
            projected
                .documents
                .insert("doctor-quota-fixture".into(), json!(chunks));
            let mut remaining =
                lasso_state::MAX_NATIVE_BYTES - 128 - serde_json::to_vec(&projected).unwrap().len();
            for chunk in &mut chunks {
                let added = remaining.min(4096 - chunk.len());
                chunk.push_str(&"x".repeat(added));
                remaining -= added;
            }
            assert_eq!(remaining, 0);
            workspace
                .commit(
                    workspace.generation().unwrap(),
                    vec![lasso_state::Change::put(
                        "doctor-quota-fixture",
                        json!(chunks),
                    )],
                )
                .unwrap();
        }
        drop(workspace);
        let mut runtime = fixture.open();
        let before = runtime.revision();
        let count = fixture.count();
        let binding = runtime.doctor_binding("fixture").unwrap();
        assert!(
            runtime
                .begin_doctor(
                    before,
                    "fixture",
                    &binding,
                    &"f".repeat(64),
                    &"b".repeat(64)
                )
                .is_err()
        );
        assert_eq!(runtime.revision(), before);
        assert_eq!(fixture.count(), count);
    }
}

#[test]
fn repeated_programs_share_preflight_digest_budget_and_distinct_bytes_are_bounded() {
    let fixture = Fixture::new(json!(vec![step("success", "block"); 32]));
    let mut runtime = fixture.open();
    assert!(runtime.doctor_binding("fixture").is_ok());
    assert_eq!(fixture.count(), 0);
    runtime.shutdown().unwrap();
    drop(runtime);
    let path = fixture.service.join("service.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut declarations = Vec::new();
    for name in ["program-one", "program-two"] {
        let binary = fixture.service.join(name);
        fs::copy(program(), &binary).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&binary)
            .unwrap()
            .set_len(20 * 1024 * 1024)
            .unwrap();
        let mut declaration = step("success", "block");
        declaration["command"] = json!(binary);
        declarations.push(declaration);
    }
    manifest["doctor"]["steps"] = json!(declarations);
    fs::write(path, manifest.to_string()).unwrap();
    let mut runtime = fixture.open();
    assert!(runtime.doctor_binding("fixture").is_err());
    assert_eq!(fixture.count(), 0);
    runtime.shutdown().unwrap();
}

#[test]
fn contradictory_terminal_counts_and_nonhex_binding_fail_closed_on_reopen() {
    let fixture = Fixture::new(json!([step("success", "block")]));
    let mut runtime = fixture.open();
    let mut run = begin(&mut runtime);
    finish(&mut runtime, &mut run);
    runtime.shutdown().unwrap();
    drop(runtime);
    let original = {
        let workspace = lasso_state::Workspace::open(&fixture.workspace).unwrap();
        workspace.read("doctor-runs-v1").unwrap().unwrap()
    };
    for changes in [
        json!({"completedSteps":0}),
        json!({"status":"failed","blocked":false}),
        json!({"status":"prepared"}),
        json!({"binding":format!("doctor-{}","z".repeat(64))}),
    ] {
        let mut document = original.clone();
        for (key, value) in changes.as_object().unwrap() {
            document[&"a".repeat(64)][key] = value.clone();
        }
        let mut workspace = lasso_state::Workspace::open(&fixture.workspace).unwrap();
        workspace
            .commit(
                workspace.generation().unwrap(),
                vec![lasso_state::Change::put("doctor-runs-v1", document)],
            )
            .unwrap();
        drop(workspace);
        assert!(Runtime::open(&fixture.workspace, &fixture.catalog, &fixture.custodian).is_err());
        assert_eq!(fixture.count(), 1);
    }
}

fn pause_crash_worker(phase: &str) {
    use std::sync::atomic::Ordering;
    static FINALIZING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if phase == "doctor_finalizing" {
        FINALIZING.store(true, Ordering::SeqCst);
    }
    let target = std::env::var("DOCTOR_CRASH_PHASE").unwrap();
    if phase == target
        && (!phase.starts_with("doctor_persistence:") || FINALIZING.load(Ordering::SeqCst))
    {
        let root = PathBuf::from(std::env::var_os("DOCTOR_CRASH_ROOT").unwrap());
        fs::write(root.join("paused"), phase).unwrap();
        loop {
            thread::sleep(Duration::from_millis(10));
        }
    }
}
#[test]
fn interrupted_doctor_worker() {
    let Some(root) = std::env::var_os("DOCTOR_CRASH_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    assert!(root.is_absolute());
    assert_eq!(
        fs::read(root.join("DOCTOR-CRASH-FIXTURE")).unwrap(),
        b"generated-doctor-crash-v1\n"
    );
    let custodian = PathBuf::from(std::env::var_os("DOCTOR_CRASH_CUSTODIAN").unwrap());
    let mut runtime =
        Runtime::open(&root.join("workspace"), &root.join("catalog"), &custodian).unwrap();
    runtime.observe(pause_crash_worker);
    let mut run = begin(&mut runtime);
    finish(&mut runtime, &mut run);
    panic!("requested crash seam was not observed");
}
#[test]
fn forced_owner_loss_keeps_intent_and_completion_at_actual_commit_points() {
    use std::{
        net::{TcpListener, TcpStream},
        process::Stdio,
    };
    for phase in [
        "doctor_prepared",
        "doctor_launch_intent",
        "doctor_task_admitted",
        "doctor_persistence:CandidateSynced",
        "doctor_persistence:JournalSynced",
        "doctor_persistence:Published",
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let mut declaration = step(
            if phase == "doctor_task_admitted" {
                "tree"
            } else {
                "success"
            },
            "block",
        );
        declaration["timeoutSeconds"] = json!(30);
        declaration["env"] = json!({"DOCTOR_TEST_ADDRESS":address.to_string()});
        let fixture = Fixture::new(json!([declaration]));
        let root = fixture._root.path();
        fs::write(
            root.join("DOCTOR-CRASH-FIXTURE"),
            b"generated-doctor-crash-v1\n",
        )
        .unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "interrupted_doctor_worker", "--nocapture"])
            .env("DOCTOR_CRASH_ROOT", root)
            .env("DOCTOR_CRASH_PHASE", phase)
            .env("DOCTOR_CRASH_CUSTODIAN", &fixture.custodian)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !root.join("paused").exists() {
            assert!(
                child.try_wait().unwrap().is_none(),
                "crash worker exited before {phase}"
            );
            assert!(Instant::now() < deadline, "crash seam deadline {phase}");
            thread::sleep(Duration::from_millis(10));
        }
        if phase == "doctor_task_admitted" {
            while TcpStream::connect(address).is_err() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(10));
            }
        }
        child.kill().unwrap();
        child.wait().unwrap();
        if phase == "doctor_task_admitted" {
            let end = Instant::now() + Duration::from_secs(8);
            while TcpStream::connect(address).is_ok() {
                assert!(
                    Instant::now() < end,
                    "custodian did not tear down descendant after creator loss"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }
        let mut reopened = fixture.open();
        let result = reopened
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .unwrap();
        let committed = phase == "doctor_persistence:Published";
        assert_eq!(
            result.status,
            if committed {
                "succeeded"
            } else {
                "unknown_after_crash"
            },
            "{phase}"
        );
        assert_eq!(
            fixture.count(),
            usize::from(!matches!(phase, "doctor_prepared" | "doctor_launch_intent")),
            "{phase}"
        );
        if committed {
            reopened.shutdown().unwrap();
        } else {
            assert!(reopened.doctor_binding("fixture").is_err());
        }
    }
}

#[test]
fn linked_reader_refusal_precedes_doctor_recovery_writes() {
    let fixture = Fixture::new(json!([step("success", "block")]));
    let mut runtime = fixture.open();
    drop(begin_operation(&mut runtime));
    drop(runtime);
    let path = fixture
        .workspace
        .join(".service-lasso/native-state/state.json");
    let before = fs::read(&path).unwrap();
    let state: Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(
        state["documents"]["doctor-runs-v1"]["a".repeat(64)]["status"],
        "prepared"
    );
    let refused = Runtime::open_checked(
        &fixture.workspace,
        &fixture.catalog,
        &fixture.custodian,
        false,
        |_| {
            Err::<((), lasso_native::runtime::commands::Coverage), _>(anyhow::anyhow!(
                "controlled linked-reader refusal"
            ))
        },
    );
    assert!(refused.is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fixture.count(), 0);
    let runtime = fixture.open();
    assert_eq!(
        runtime
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .unwrap()
            .status,
        "unknown_after_crash"
    );
    assert_eq!(fixture.count(), 0);
}

#[test]
fn occupied_command_custody_refuses_doctor_without_a_second_effect() {
    use lasso_native::runtime::{CommandInput, CommandOrigin};
    use sha2::{Digest, Sha256};
    let fixture = Fixture::new(json!([step("success", "block")]));
    let other = fixture.catalog.join("other");
    fs::create_dir(&other).unwrap();
    let manifest = json!({"id":"other","name":"Other","executable":program(),"actions":{"hold":{"mode":"command","args":["sleep"],"requiresConfirmation":true,"timeoutSeconds":15,"nativeSubcommandsSha256":format!("{:x}",Sha256::digest(fs::read(program()).unwrap()))}}});
    fs::write(other.join("service.json"), manifest.to_string()).unwrap();
    let mut runtime = fixture.open();
    let binding = runtime.doctor_binding("fixture").unwrap();
    let owner = "c".repeat(64);
    let key = "d".repeat(64);
    runtime
        .claim_command(
            &owner,
            &key,
            "other",
            "hold",
            CommandInput {
                params: &json!({}),
                inline: None,
                reference_id: None,
                confirmed: true,
                origin: CommandOrigin::Manual,
            },
        )
        .unwrap();
    assert!(runtime.command_occupies_service("other"));
    assert!(runtime.doctor_binding("fixture").is_err());
    assert!(
        runtime
            .begin_doctor(
                runtime.revision(),
                "fixture",
                &binding,
                &"a".repeat(64),
                &"b".repeat(64)
            )
            .is_err()
    );
    assert!(
        runtime
            .doctor_result(&"a".repeat(64), &"b".repeat(64))
            .unwrap()
            .is_none()
    );
    runtime.cancel_command(&owner, &key).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while runtime.command_occupies_service("other") {
        runtime.poll_commands().unwrap();
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fixture.count(), 0);
    assert!(runtime.doctor_binding("fixture").is_ok());
    runtime.shutdown().unwrap();
}
