use lasso_native::runtime::{Request, RestartDoctorClaim, RestartDoctorRun, Runtime, inbox};
use lasso_state::Change;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};
fn hash(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}
fn program() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let d = tempfile::tempdir().unwrap().keep();
        let source = d.join("program.rs");
        fs::write(&source, include_str!("fixtures/doctor_program.rs")).unwrap();
        let bin = d.join(format!("program{}", std::env::consts::EXE_SUFFIX));
        assert!(
            Command::new("rustc")
                .args(["--edition=2024", "-o"])
                .arg(&bin)
                .arg(source)
                .status()
                .unwrap()
                .success()
        );
        bin
    })
}
struct Fixture {
    _root: Option<tempfile::TempDir>,
    root: PathBuf,
    catalog: PathBuf,
    service: PathBuf,
    custodian: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Some(root) = self._root.take()
        {
            eprintln!(
                "Retained generated restart fixture {}",
                root.keep().display()
            );
        }
    }
}
impl Fixture {
    fn new(mode: &str, policy: &str) -> Self {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("workspace");
        let mut ws = lasso_state::create_private_workspace(&root).unwrap();
        ws.commit(
            0,
            vec![Change::put(
                inbox::KEY,
                inbox::fresh_inbox_document(&ws).unwrap(),
            )],
        )
        .unwrap();
        drop(ws);
        let catalog = d.path().join("catalog");
        let service = catalog.join("demo");
        fs::create_dir_all(&service).unwrap();
        let main = d
            .path()
            .join(format!("main-program{}", std::env::consts::EXE_SUFFIX));
        let doctor = d
            .path()
            .join(format!("doctor-program{}", std::env::consts::EXE_SUFFIX));
        fs::copy(program(), &main).unwrap();
        fs::copy(program(), &doctor).unwrap();
        fs::write(service.join("service.json"),json!({"id":"demo","name":"Demo","executable":main,"args":["sleep"],"doctor":{"enabled":true,"steps":[{"name":mode,"command":doctor,"args":[mode],"timeoutSeconds":1,"failurePolicy":policy}]}}).to_string()).unwrap();
        let custodian = Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
            "lasso-process-custodian{}",
            std::env::consts::EXE_SUFFIX
        ));
        Self {
            _root: Some(d),
            root,
            catalog,
            service,
            custodian,
        }
    }
    fn open(&self) -> Runtime {
        Runtime::open(&self.root, &self.catalog, &self.custodian).unwrap()
    }
    fn count(&self) -> usize {
        fs::read_to_string(self.service.join("invocations"))
            .unwrap_or_default()
            .lines()
            .count()
    }
    fn main_count(&self) -> usize {
        fn count(path: &Path) -> usize {
            fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        count(&path)
                    } else if path.file_name().is_some_and(|n| n == "invocations") {
                        fs::read_to_string(path).unwrap().lines().count()
                    } else {
                        0
                    }
                })
                .sum()
        }
        count(
            &self
                .root
                .join(".service-lasso/native-state/services/run/demo"),
        )
    }
    fn configured(&self) -> Runtime {
        let mut rt = self.open();
        act(&mut rt, "configure").unwrap();
        rt
    }
}
fn act(rt: &mut Runtime, action: &str) -> anyhow::Result<Value> {
    rt.dispatch(Request {
        action: action.into(),
        service_id: Some("demo".into()),
        generation: Some(rt.revision()),
        offline: true,
    })
}
fn begin(rt: &mut Runtime, n: u32) -> RestartDoctorRun {
    begin_for(rt, n, 120_000)
}
fn begin_for(rt: &mut Runtime, n: u32, millis: i64) -> RestartDoctorRun {
    begin_for_expiring(rt, n, millis).0
}
fn begin_for_expiring(
    rt: &mut Runtime,
    n: u32,
    millis: i64,
) -> (RestartDoctorRun, chrono::DateTime<chrono::Utc>) {
    let binding = rt.restart_doctor_binding("demo").unwrap();
    let expires = chrono::Utc::now() + chrono::Duration::milliseconds(millis);
    let claim = RestartDoctorClaim {
        operation_id: format!("restart-doctor-operation-{n:032x}"),
        plan_id: format!("restart-doctor-plan-{n:032x}"),
        definition_revision: rt.inventory.digest.clone(),
        generation: rt.revision(),
        epoch: 1,
        expires_at: expires.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    (
        rt.begin_restart_doctor(
            "demo",
            &binding,
            &hash(&format!("key{n}")),
            &hash("actor"),
            &hash("request"),
            claim,
            &|| true,
        )
        .unwrap(),
        expires,
    )
}
fn finish(
    rt: &mut Runtime,
    run: &mut RestartDoctorRun,
) -> lasso_native::runtime::RestartDoctorResult {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(out) = rt.poll_restart_doctor(run, 1, &|| true).unwrap() {
            return out;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn real_initial_configuration_runs_no_doctor_and_ordinary_launch_stays_refused() {
    let f = Fixture::new("success", "block");
    let mut rt = f.open();
    assert!(rt.restart_doctor_binding("demo").is_err());
    assert_eq!(f.count(), 0);
    act(&mut rt, "configure").unwrap();
    assert_eq!(f.count(), 0);
    assert!(!rt.running("demo"));
    assert!(act(&mut rt, "start").is_err());
    assert!(!rt.running("demo"));
    assert!(rt.restart_doctor_binding("demo").is_ok());
    let state: Value = serde_json::from_slice(
        &fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap(),
    )
    .unwrap();
    assert!(
        state["documents"]["lifecycle-v1"]
            .get("restart_doctor_epoch")
            .is_none()
    );
}
#[test]
fn initial_and_live_restarts_use_owned_preflight_and_committed_linkage() {
    let f = Fixture::new("success", "block");
    let mut rt = f.configured();
    let mut run = begin(&mut rt, 1);
    assert_eq!(finish(&mut rt, &mut run).status, "succeeded");
    let old = act(&mut rt, "status").unwrap()["pid"].clone();
    assert!(old.is_u64());
    assert_eq!(f.count(), 1);
    let mut run = begin(&mut rt, 2);
    assert_eq!(finish(&mut rt, &mut run).status, "succeeded");
    let new = act(&mut rt, "status").unwrap()["pid"].clone();
    assert_ne!(old, new);
    assert_eq!(f.count(), 2);
    rt.shutdown().unwrap();
    drop(rt);
    let mut reopened = f.open();
    assert!(!reopened.running("demo"));
    assert_eq!(
        reopened
            .restart_doctor_result(&hash("key2"), &hash("actor"), &hash("request"))
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    let mut run = begin(&mut reopened, 3);
    assert_eq!(finish(&mut reopened, &mut run).status, "succeeded");
    assert_eq!(f.count(), 3);
    reopened.shutdown().unwrap();
}
#[test]
fn block_warn_continue_and_timeout_have_truthful_native_outcomes() {
    for (mode, policy, expected) in [
        ("failure", "block", "failed"),
        ("failure", "warn", "succeeded"),
        ("failure", "continue", "succeeded"),
        ("sleep", "block", "failed"),
    ] {
        let f = Fixture::new(mode, policy);
        let mut rt = f.configured();
        let mut run = begin(&mut rt, 1);
        assert_eq!(finish(&mut rt, &mut run).status, expected);
        assert_eq!(rt.running("demo"), expected == "succeeded");
        assert_eq!(f.count(), 1);
        rt.shutdown().unwrap();
    }
}

fn prepared_panic(phase: &str) {
    assert_ne!(
        phase, "restart_doctor_prepared",
        "controlled prepared boundary"
    );
}
fn previous_reader_control(f: &Fixture, old: &Path) {
    let output = Command::new(old)
        .arg("supervise")
        .args([&f.root, &f.catalog, &f.custodian])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "previous reader control refused before restart adoption"
    );
    let mut framed = std::io::Cursor::new(&output.stdout);
    let ready: Value =
        serde_json::from_slice(&lasso_process::read_frame(&mut framed).unwrap()).unwrap();
    assert_eq!(ready["ok"], true);
    assert!(ready["generation"].as_u64().is_some_and(|g| g > 0));
    assert_eq!(framed.position(), output.stdout.len() as u64);
    assert_eq!(f.count(), 0, "previous reader control executed Doctor");
    assert_eq!(f.main_count(), 0, "previous reader control launched target");
}
#[test]
#[ignore = "requires explicit immutable previous-reader binary and hash"]
fn unchanged_reader_refuses_prepared_without_child_and_completed_before_writes() {
    let old = PathBuf::from(std::env::var_os("RESTART_PREVIOUS_READER").unwrap());
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(&old).unwrap())),
        std::env::var("RESTART_PREVIOUS_READER_SHA256").unwrap()
    );
    for completed in [false, true] {
        let f = Fixture::new("success", "block");
        let mut rt = f.configured();
        rt.shutdown().unwrap();
        drop(rt);
        previous_reader_control(&f, &old);
        let mut rt = f.open();
        if completed {
            let mut run = begin(&mut rt, 1);
            assert_eq!(finish(&mut rt, &mut run).status, "succeeded");
            rt.shutdown().unwrap();
        } else {
            rt.observe(prepared_panic);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| begin(&mut rt, 1)))
                    .is_err()
            );
        }
        drop(rt);
        let path = f.root.join(".service-lasso/native-state/state.json");
        let before = fs::read(&path).unwrap();
        let value: Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(
            value["documents"]["lifecycle-v1"]["restart_doctor_epoch"],
            1
        );
        if !completed {
            assert!(value["documents"].get("doctor-runs-v1").is_none());
            assert_eq!(f.count(), 0);
        }
        let output = Command::new(&old)
            .arg("supervise")
            .args([&f.root, &f.catalog, &f.custodian])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            output.stdout.is_empty(),
            "previous reader emitted readiness before refusal"
        );
        assert_eq!(value["minimumReaderVersion"], 2);
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("invalid or corrupt state"),
            "wrong previous-reader refusal"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        if completed {
            let mut reopened = f.open();
            assert!(!reopened.running("demo"));
            let mut run = begin(&mut reopened, 2);
            assert_eq!(finish(&mut reopened, &mut run).status, "succeeded");
            assert_eq!(f.count(), 2);
            reopened.shutdown().unwrap();
        } else {
            assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
            let state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let rows = state["documents"]["restart-doctor-v1"].as_object().unwrap();
            assert!(rows.values().all(|r| r["phase"] == "unknown_after_crash"));
            assert_eq!(f.count(), 0);
            let recovered = fs::read(&path).unwrap();
            assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
            assert_eq!(fs::read(&path).unwrap(), recovered);
        }
        println!(
            "restart_schema_case={}",
            json!({"completed":completed,"previousControl":true,"minimumReaderFenced":true,"preservedBytes":true,"recoveryChecked":true})
        );
    }
}

#[test]
fn invalid_configuration_and_revoked_original_authority_execute_nothing() {
    let f = Fixture::new("success", "block");
    let path = f.service.join("service.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["doctor"]["steps"][0]["command"] = json!("/definitely-missing-restart-doctor");
    fs::write(&path, manifest.to_string()).unwrap();
    let mut rt = f.open();
    assert!(act(&mut rt, "configure").is_err());
    assert_eq!(f.count(), 0);
    assert!(!rt.running("demo"));
    rt.shutdown().unwrap();
    drop(rt);

    let f = Fixture::new("success", "block");
    let mut rt = f.configured();
    let before = fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap();
    let binding = rt.restart_doctor_binding("demo").unwrap();
    let claim = RestartDoctorClaim {
        operation_id: format!("restart-doctor-operation-{:032x}", 91),
        plan_id: format!("restart-doctor-plan-{:032x}", 91),
        definition_revision: rt.inventory.digest.clone(),
        generation: rt.revision(),
        epoch: 1,
        expires_at: (chrono::Utc::now() + chrono::Duration::seconds(120))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    assert!(
        rt.begin_restart_doctor(
            "demo",
            &binding,
            &hash("denied-key"),
            &hash("actor"),
            &hash("request"),
            claim,
            &|| false
        )
        .is_err()
    );
    assert_eq!(
        before,
        fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap()
    );
    assert_eq!(f.count(), 0);
    assert!(!rt.running("demo"));
    rt.shutdown().unwrap();
}

fn pause_at_restart_boundary(phase: &str) {
    let expected = std::env::var("RESTART_KILL_PHASE").unwrap();
    if expected == "doctor_live_child" && phase == "doctor_launch_intent" {
        fs::write(std::env::var_os("RESTART_KILL_REACHED").unwrap(), b"intent").unwrap();
        return;
    }
    if phase == expected {
        fs::write(
            std::env::var_os("RESTART_KILL_REACHED").unwrap(),
            b"committed",
        )
        .unwrap();
        loop {
            thread::sleep(Duration::from_millis(10));
        }
    }
}
#[test]
#[ignore = "owned subprocess of physical_kill_boundaries_fail_closed_without_replay"]
fn restart_doctor_physical_kill_child() {
    let base = PathBuf::from(std::env::var_os("RESTART_KILL_ROOT").unwrap());
    let f = Fixture {
        _root: None,
        root: base.join("workspace"),
        catalog: base.join("catalog"),
        service: base.join("catalog/demo"),
        custodian: PathBuf::from(std::env::var_os("RESTART_KILL_CUSTODIAN").unwrap()),
    };
    let mut rt = f.open();
    let live = std::env::var("RESTART_KILL_LIVE").is_ok_and(|s| s == "1");
    if live {
        let mut first = begin(&mut rt, 1);
        assert_eq!(finish(&mut rt, &mut first).status, "succeeded");
        assert!(rt.running("demo"));
    }
    rt.observe(pause_at_restart_boundary);
    let mut run = begin(&mut rt, if live { 2 } else { 1 });
    finish(&mut rt, &mut run);
    panic!("requested kill boundary was not reached");
}
struct OwnedChild(std::process::Child);
impl Drop for OwnedChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[test]
#[ignore = "requires explicit immutable previous-reader binary and hash"]
fn physical_kill_boundaries_fail_closed_without_replay() {
    let old = PathBuf::from(std::env::var_os("RESTART_PREVIOUS_READER").unwrap());
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(&old).unwrap())),
        std::env::var("RESTART_PREVIOUS_READER_SHA256").unwrap()
    );
    for live in [false, true] {
        for (phase, initial_doctors) in [
            ("restart_doctor_prepared", 0),
            ("doctor_prepared", 0),
            ("doctor_live_child", 1),
            ("restart_doctor_child_admitted", 0),
            ("restart_doctor_stopped", 1),
            ("restart_doctor_launch_intent", 1),
        ] {
            let expected_doctors = initial_doctors + usize::from(live);
            let f = Fixture::new(
                if phase == "doctor_live_child" {
                    "sleep"
                } else {
                    "success"
                },
                if phase == "doctor_live_child" {
                    "continue"
                } else {
                    "block"
                },
            );
            let mut rt = f.configured();
            rt.shutdown().unwrap();
            drop(rt);
            previous_reader_control(&f, &old);
            let marker = f.root.parent().unwrap().join("kill-reached");
            let mut child = OwnedChild(
                Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "restart_doctor_physical_kill_child",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env("RESTART_KILL_ROOT", f.root.parent().unwrap())
                    .env("RESTART_KILL_CUSTODIAN", &f.custodian)
                    .env("RESTART_KILL_PHASE", phase)
                    .env("RESTART_KILL_REACHED", &marker)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .env("RESTART_KILL_LIVE", if live { "1" } else { "" })
                    .spawn()
                    .unwrap(),
            );
            let deadline = Instant::now() + Duration::from_secs(10);
            while !marker.exists() {
                assert!(
                    child.0.try_wait().unwrap().is_none(),
                    "boundary child exited before {phase}"
                );
                assert!(Instant::now() < deadline, "boundary not reached: {phase}");
                thread::sleep(Duration::from_millis(10));
            }
            if phase == "doctor_live_child" {
                while f.count() != expected_doctors {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(5));
                }
                let observed: Value = serde_json::from_slice(
                    &fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap(),
                )
                .unwrap();
                assert!(
                    observed["documents"]["doctor-runs-v1"]
                        .as_object()
                        .unwrap()
                        .values()
                        .any(|r| r["status"] == "running")
                );
                assert!(child.0.try_wait().unwrap().is_none());
            }
            child.0.kill().unwrap();
            assert!(!child.0.wait().unwrap().success());
            let teardown = Instant::now() + Duration::from_secs(3);
            for name in ["custody.lock", "doctor-custody.lock"] {
                let path = f
                    .root
                    .join(".service-lasso/native-state/services/run/demo")
                    .join(name);
                while path.exists() {
                    let file = fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(&path)
                        .unwrap();
                    if file.try_lock().is_ok() && file.metadata().unwrap().len() == 0 {
                        break;
                    }
                    assert!(
                        Instant::now() < teardown,
                        "owned custody did not settle at {phase}"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
            }
            assert_eq!(f.count(), expected_doctors, "wrong Doctor count at {phase}");
            let path = f.root.join(".service-lasso/native-state/state.json");
            let before = fs::read(&path).unwrap();
            let output = Command::new(&old)
                .arg("supervise")
                .args([&f.root, &f.catalog, &f.custodian])
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(
                output.stdout.is_empty(),
                "previous reader emitted readiness before refusal"
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&before).unwrap()["minimumReaderVersion"],
                2
            );
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("invalid or corrupt state"),
                "wrong previous-reader refusal"
            );
            assert_eq!(fs::read(&path).unwrap(), before);
            assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
            assert_eq!(f.count(), expected_doctors);
            let recovered = fs::read(&path).unwrap();
            let value: Value = serde_json::from_slice(&recovered).unwrap();
            let rows = value["documents"]["restart-doctor-v1"].as_object().unwrap();
            assert_eq!(rows.len(), 1 + usize::from(live));
            let interrupted = format!("restart-doctor-operation-{:032x}", if live { 2 } else { 1 });
            assert_eq!(
                rows.values()
                    .filter(|r| r["claim"]["operationId"] == interrupted
                        && r["phase"] == "unknown_after_crash")
                    .count(),
                1
            );
            if live {
                assert_eq!(
                    rows.values().filter(|r| r["phase"] == "succeeded").count(),
                    1
                );
            }
            assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
            assert_eq!(fs::read(&path).unwrap(), recovered);
            assert_eq!(f.count(), expected_doctors);
            assert_eq!(
                f.main_count(),
                usize::from(live),
                "new main process was launched at {phase}"
            );
            println!(
                "restart_reader_case={}",
                json!({"phase":phase,"initialLive":live,"previousControl":true,"minimumReaderFenced":true,"preservedBytes":true,"recoveryChecked":true})
            );
        }
    }
}

thread_local! {
    static EXPIRY_DEADLINE: std::cell::Cell<Option<chrono::DateTime<chrono::Utc>>> =
        const { std::cell::Cell::new(None) };
}
fn wait_until_expired(phase: &str, target: &str) {
    if phase == target {
        let deadline = EXPIRY_DEADLINE.with(|deadline| deadline.get()).unwrap();
        while chrono::Utc::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
    }
}
fn expire_at_stop_intent(phase: &str) {
    wait_until_expired(phase, "restart_doctor_stop_intent");
}
fn expire_at_launch_intent(phase: &str) {
    wait_until_expired(phase, "restart_doctor_launch_intent");
}
#[test]
fn authority_expiry_crossing_preflight_cannot_stop_or_launch() {
    const EXPIRY_WINDOW_MS: i64 = 5_000;
    for post_stop in [false, true] {
        let f = Fixture::new("success", "block");
        let mut rt = f.configured();
        let mut original = begin(&mut rt, 1);
        assert_eq!(finish(&mut rt, &mut original).status, "succeeded");
        let original_pid = act(&mut rt, "status").unwrap()["pid"].clone();
        rt.observe(if post_stop {
            expire_at_launch_intent
        } else {
            expire_at_stop_intent
        });
        let (mut run, expires) = begin_for_expiring(&mut rt, 2, EXPIRY_WINDOW_MS);
        EXPIRY_DEADLINE.with(|deadline| deadline.set(Some(expires)));
        let result = finish(&mut rt, &mut run);
        EXPIRY_DEADLINE.with(|deadline| deadline.set(None));
        assert_ne!(result.status, "succeeded");
        assert_eq!(f.count(), 2);
        if post_stop {
            assert!(!rt.running("demo"));
        } else {
            assert!(rt.running("demo"));
            assert_eq!(act(&mut rt, "status").unwrap()["pid"], original_pid);
        }
        assert_eq!(f.main_count(), 1, "expired grant launched replacement");
        rt.shutdown().unwrap();
    }
}
#[test]
fn actual_workspace_capacity_refuses_restart_before_parent_or_child_effects() {
    let f = Fixture::new("success", "block");
    let mut rt = f.configured();
    rt.shutdown().unwrap();
    drop(rt);
    let mut ws = lasso_state::Workspace::open(&f.root).unwrap();
    let used = serde_json::to_vec(&ws.snapshot().unwrap()).unwrap().len();
    let mut remaining = lasso_state::MAX_NATIVE_BYTES - used - 16 * 1024;
    let mut padding = serde_json::Map::new();
    while remaining > 0 {
        let n = remaining.min(4000);
        padding.insert(format!("p{}", padding.len()), json!("x".repeat(n)));
        remaining -= n;
    }
    ws.commit(
        ws.generation().unwrap(),
        vec![Change::put("restart-padding", Value::Object(padding))],
    )
    .unwrap();
    drop(ws);
    let mut rt = f.open();
    let state = f.root.join(".service-lasso/native-state/state.json");
    let before = fs::read(&state).unwrap();
    let binding = rt.restart_doctor_binding("demo").unwrap();
    let claim = RestartDoctorClaim {
        operation_id: format!("restart-doctor-operation-{:032x}", 95),
        plan_id: format!("restart-doctor-plan-{:032x}", 95),
        definition_revision: rt.inventory.digest.clone(),
        generation: rt.revision(),
        epoch: 1,
        expires_at: (chrono::Utc::now() + chrono::Duration::seconds(120))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    let error = match rt.begin_restart_doctor(
        "demo",
        &binding,
        &hash("capacity-key"),
        &hash("actor"),
        &hash("request"),
        claim,
        &|| true,
    ) {
        Ok(_) => panic!("full workspace admitted restart custody"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("capacity"));
    assert_eq!(fs::read(&state).unwrap(), before);
    assert_eq!(f.count(), 0);
    assert_eq!(f.main_count(), 0);
    assert!(!rt.running("demo"));
    rt.shutdown().unwrap();
}

#[test]
#[ignore = "requires explicit immutable previous-reader binary and hash"]
fn published_marker_refusal_preserves_native_recovery_files() {
    let old = PathBuf::from(std::env::var_os("RESTART_PREVIOUS_READER").unwrap());
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(&old).unwrap())),
        std::env::var("RESTART_PREVIOUS_READER_SHA256").unwrap()
    );
    for phase in [
        "CandidateSynced",
        "JournalSynced",
        #[cfg(target_os = "linux")]
        "CandidateRestaged",
        "Published",
        "Accepted",
        "Cleaned",
    ] {
        let f = Fixture::new("success", "block");
        let mut rt = f.configured();
        rt.shutdown().unwrap();
        drop(rt);
        previous_reader_control(&f, &old);
        let marker = f.root.parent().unwrap().join("publication-held");
        let mut child = OwnedChild(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "restart_doctor_physical_kill_child", "--ignored"])
                .env("RESTART_KILL_ROOT", f.root.parent().unwrap())
                .env("RESTART_KILL_CUSTODIAN", &f.custodian)
                .env("RESTART_KILL_PHASE", format!("persistence:{phase}"))
                .env("RESTART_KILL_REACHED", &marker)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(8);
        while !marker.exists() {
            assert!(child.0.try_wait().unwrap().is_none());
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        child.0.kill().unwrap();
        child.0.wait().unwrap();
        let directory = f.root.join(".service-lasso/native-state");
        let names = [
            "state.json",
            "accepted.json",
            "candidate.json",
            "journal.json",
            "accepted.tmp",
        ];
        let image = || {
            names
                .iter()
                .map(|n| fs::read(directory.join(n)).ok())
                .collect::<Vec<_>>()
        };
        let before = image();
        let output = Command::new(&old)
            .arg("supervise")
            .args([&f.root, &f.catalog, &f.custodian])
            .output()
            .unwrap();
        let uncommitted = matches!(
            phase,
            "CandidateSynced" | "JournalSynced" | "CandidateRestaged"
        );
        let allowed = phase == "CandidateSynced";
        if allowed {
            assert!(output.status.success());
            let ready: Value = serde_json::from_slice(
                &lasso_process::read_frame(&mut std::io::Cursor::new(&output.stdout)).unwrap(),
            )
            .unwrap();
            assert_eq!(ready["ok"], true);
        } else {
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr).contains("invalid or corrupt state"));
            assert!(
                before == image(),
                "prior reader changed recovery data at {phase}"
            );
        }
        if uncommitted {
            let mut reopened = f.open();
            assert!(!reopened.running("demo"));
            reopened.shutdown().unwrap();
            drop(reopened);
            let value: Value =
                serde_json::from_slice(&fs::read(directory.join("state.json")).unwrap()).unwrap();
            assert!(value.get("minimumReaderVersion").is_none());
            assert!(value["documents"].get("restart-doctor-v1").is_none());
        } else {
            assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
            let mut ws = lasso_state::Workspace::open(&f.root).unwrap();
            let prior = ws.read("restart-doctor-v1").unwrap().unwrap();
            assert!(
                prior
                    .as_object()
                    .unwrap()
                    .values()
                    .all(|r| r["phase"] == "unknown_after_crash")
            );
            let revision = ws.generation().unwrap();
            ws.commit(
                revision,
                vec![Change::put("unrelated", json!("preserve custody"))],
            )
            .unwrap();
            assert_eq!(ws.snapshot().unwrap().minimum_reader_version(), 2);
            assert_eq!(ws.read("restart-doctor-v1").unwrap().unwrap(), prior);
            drop(ws);
            assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
            let before = image();
            let output = Command::new(&old)
                .arg("supervise")
                .args([&f.root, &f.catalog, &f.custodian])
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            assert!(image() == before);
        }
        assert_eq!(f.count(), 0);
        assert_eq!(f.main_count(), 0);
        println!(
            "restart_publication_case={}",
            json!({"phase":phase,"previousControl":true,"uncommitted":uncommitted,"oldReaderAllowed":allowed,"beforeWritesFenced":!allowed,"newReaderRecoveryChecked":true,"minimumAfterRecovery":if uncommitted{1}else{2},"automaticEffects":0})
        );
    }
}

#[test]
fn native_stopped_control_rejects_unresolved_restart_custody() {
    for completed in [false, true] {
        let f = Fixture::new("success", "block");
        let mut rt = f.configured();
        if completed {
            let mut run = begin(&mut rt, 1);
            assert_eq!(finish(&mut rt, &mut run).status, "succeeded");
        } else {
            rt.observe(prepared_panic);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _ = begin(&mut rt, 1);
                }))
                .is_err()
            );
            rt.observe(|_| {});
        }
        rt.shutdown().unwrap();
        drop(rt);
        let before = fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap();
        assert_eq!(
            lasso_native::runtime::native_quiescent(&f.root, &f.catalog).unwrap(),
            completed
        );
        assert_eq!(
            fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap(),
            before
        );
        assert_eq!(f.count(), usize::from(completed));
    }
}

#[test]
fn broker_declared_service_is_refused_before_program_reads_or_effects() {
    let f = Fixture::new("success", "block");
    let path = f.service.join("service.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["broker"] = json!({"require":"hardened"});
    manifest["doctor"]["steps"][0]["command"] = json!(f.service.join("missing-doctor"));
    manifest["executable"] = json!(f.service.join("missing-service"));
    fs::write(&path, manifest.to_string()).unwrap();
    let mut rt = f.open();
    let state = f.root.join(".service-lasso/native-state/state.json");
    let before = fs::read(&state).unwrap();
    let revision = rt.revision();
    let error = rt.restart_doctor_binding("demo").unwrap_err().to_string();
    assert!(
        error.contains("unsupported launch policy: broker"),
        "{error}"
    );
    assert_eq!(rt.revision(), revision);
    assert_eq!(fs::read(&state).unwrap(), before);
    assert_eq!(f.count(), 0);
    assert_eq!(f.main_count(), 0);
    assert!(!rt.running("demo"));
    assert!(act(&mut rt, "configure").is_err());
    assert_eq!(fs::read(&state).unwrap(), before);
}

static RESTART_AUTH_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
fn revoke_at_stop_intent(phase: &str) {
    if phase == "restart_doctor_stop_intent" {
        RESTART_AUTH_LIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
#[test]
fn revoked_at_stop_intent_retains_real_original_owner_without_replay() {
    use std::sync::atomic::Ordering;
    RESTART_AUTH_LIVE.store(true, Ordering::SeqCst);
    let f = Fixture::new("success", "block");
    let mut rt = f.configured();
    let mut first = begin(&mut rt, 1);
    assert_eq!(finish(&mut rt, &mut first).status, "succeeded");
    let old = act(&mut rt, "status").unwrap()["pid"].clone();
    let mut next = begin(&mut rt, 2);
    rt.observe(revoke_at_stop_intent);
    let until = Instant::now() + Duration::from_secs(8);
    let result = loop {
        if let Some(result) = rt
            .poll_restart_doctor(&mut next, 1, &|| RESTART_AUTH_LIVE.load(Ordering::SeqCst))
            .unwrap()
        {
            break result;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(result.status, "cancelled");
    assert_eq!(act(&mut rt, "status").unwrap()["pid"], old);
    assert!(rt.running("demo"));
    assert_eq!(f.count(), 2);
    let state: Value = serde_json::from_slice(
        &fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(state["documents"]["lifecycle-v1"]["launches"]["demo"], 1);
    assert!(Runtime::open(&f.root, &f.catalog, &f.custodian).is_err());
    assert_eq!(act(&mut rt, "status").unwrap()["pid"], old);
    rt.observe(|_| {});
    rt.shutdown().unwrap();
    drop(rt);
    let mut reopened = f.open();
    assert!(!reopened.running("demo"));
    assert_eq!(
        reopened
            .restart_doctor_result(&hash("key2"), &hash("actor"), &hash("request"))
            .unwrap()
            .unwrap()
            .status,
        "cancelled"
    );
    assert_eq!(f.count(), 2);
    reopened.shutdown().unwrap();
}

static DOCTOR_AUTH_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
fn revoke_at_doctor_launch_intent(phase: &str) {
    if phase == "doctor_launch_intent" {
        DOCTOR_AUTH_LIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
#[test]
fn revoked_at_doctor_launch_intent_refuses_process_effect() {
    use std::sync::atomic::Ordering;
    DOCTOR_AUTH_LIVE.store(true, Ordering::SeqCst);
    let f = Fixture::new("success", "block");
    let mut rt = f.configured();
    let mut first = begin(&mut rt, 1);
    assert_eq!(finish(&mut rt, &mut first).status, "succeeded");
    let old = act(&mut rt, "status").unwrap()["pid"].clone();
    let mut next = begin(&mut rt, 2);
    rt.observe(revoke_at_doctor_launch_intent);
    let until = Instant::now() + Duration::from_secs(8);
    let result = loop {
        if let Some(result) = rt
            .poll_restart_doctor(&mut next, 1, &|| DOCTOR_AUTH_LIVE.load(Ordering::SeqCst))
            .unwrap()
        {
            break result;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(result.status, "cancelled");
    assert_eq!(f.count(), 1, "revoked Doctor step executed");
    assert_eq!(act(&mut rt, "status").unwrap()["pid"], old);
    assert!(rt.running("demo"));
    rt.observe(|_| {});
    rt.shutdown().unwrap();
    drop(rt);
    let mut reopened = f.open();
    assert!(!reopened.running("demo"));
    assert_eq!(
        reopened
            .restart_doctor_result(&hash("key2"), &hash("actor"), &hash("request"))
            .unwrap()
            .unwrap()
            .status,
        "cancelled"
    );
    assert_eq!(f.count(), 1);
    reopened.shutdown().unwrap();
}
