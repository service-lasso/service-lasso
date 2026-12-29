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
        ("ignore", "succeeded", 2, false),
    ] {
        let fixture = Fixture::new(json!([step("failure", policy), step("success", "block")]));
        let mut runtime = fixture.open();
        let mut run = begin(&mut runtime);
        let result = finish(&mut runtime, &mut run);
        assert_eq!(result.status, status);
        assert_eq!(result.blocked, blocked);
        assert_eq!(result.failed_steps, 1);
        assert_eq!(fixture.count(), count);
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
        let mut run = begin(&mut runtime);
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
    let mut run = begin(&mut runtime);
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
