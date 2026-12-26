use lasso_catalog::{Candidate, Host, Receipt, resolve};
use lasso_native::runtime::{ManagedUpdateOptions, ReleaseAction, Runtime, RuntimeAction, inbox};
use lasso_state::{Change, Workspace};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};
fn hash(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data.as_ref()))
}
fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
struct Fixture {
    _root: tempfile::TempDir,
    root: PathBuf,
    catalog: PathBuf,
    prior: String,
    next: String,
    old_command: PathBuf,
    new_command: PathBuf,
    bytes: Vec<u8>,
}
impl Fixture {
    fn new(mode: &str, with_inbox: bool, unpinned: bool, window: bool) -> Self {
        let temp = tempfile::Builder::new()
            .prefix("lasso-update-policy-")
            .tempdir()
            .unwrap();
        fs::write(
            temp.path().join("UPDATE-POLICY-FIXTURE"),
            b"generated-update-policy-v1\n",
        )
        .unwrap();
        let root = temp.path().join("workspace");
        let catalog = temp.path().join("catalog");
        let mut ws = lasso_state::create_private_workspace(&root).unwrap();
        if with_inbox {
            let source = inbox::fresh_inbox_document(&ws).unwrap();
            ws.commit(0, vec![Change::put(inbox::KEY, source)]).unwrap();
        }
        drop(ws);
        let prior = hash("prior archive");
        let next = hash("next archive");
        let command = if cfg!(windows) { "tool.exe" } else { "tool" };
        let mut manifest = json!({"id":"fixture","name":"Fixture","version":"1","artifact":{"kind":"archive","source":{"type":"github-release","repo":"fixture/catalog","tag":"v1"},"platforms":{"default":{"command":command,"args":["sleep"],"assetName":"fixture.zip","archiveType":"zip","sha256":prior}}},"updates":{"mode":mode,"track":"v2","candidate":{"tag":"v2","sha256":next}}});
        if unpinned {
            manifest["artifact"]["platforms"]["default"]
                .as_object_mut()
                .unwrap()
                .remove("sha256");
        }
        if window {
            manifest["updates"]["installWindow"] =
                json!({"start":"00:00","end":"00:00","timezone":"UTC","days":[]});
        }
        fs::create_dir_all(catalog.join("fixture")).unwrap();
        fs::write(catalog.join("fixture/service.json"), manifest.to_string()).unwrap();
        let base = resolve(&manifest, &Host::current()).unwrap();
        let candidate = Candidate {
            tag: "v2".into(),
            sha256: next.clone(),
        };
        let bytes = fs::read(tool("fixture")).unwrap();
        let mut commands = Vec::new();
        for (selection, sha) in [
            (base.clone(), prior.clone()),
            (candidate.selection(&base).unwrap(), next.clone()),
        ] {
            let active = root
                .join(".service-lasso/native-state/services/artifacts")
                .join(hash(serde_json::to_vec(&selection).unwrap()));
            let payload = active.join("payload");
            fs::create_dir_all(&payload).unwrap();
            let command = payload.join(command);
            fs::write(&command, &bytes).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&command, fs::Permissions::from_mode(0o600)).unwrap();
            }
            let receipt = Receipt {
                selection,
                sha256: sha,
                size: 13,
                root: payload,
                command: command.clone(),
                args: vec!["sleep".into()],
                reused: false,
                files: [(
                    command.file_name().unwrap().to_str().unwrap().into(),
                    hash(&bytes),
                )]
                .into(),
            };
            fs::write(
                active.join("receipt.json"),
                serde_json::to_vec(&receipt).unwrap(),
            )
            .unwrap();
            commands.push(command);
        }
        Self {
            _root: temp,
            root,
            catalog,
            prior,
            next,
            old_command: commands[0].clone(),
            new_command: commands[1].clone(),
            bytes,
        }
    }
    fn open(&self) -> Runtime {
        Runtime::open(&self.root, &self.catalog, &tool("custodian")).unwrap()
    }
    fn install(&self, rt: &mut Runtime) -> Value {
        rt.dispatch(serde_json::from_value(json!({"action":"install","serviceId":"fixture","generation":rt.revision(),"offline":true})).unwrap()).unwrap()
    }
    fn apply(&self, rt: &mut Runtime, action: ReleaseAction) -> anyhow::Result<()> {
        rt.apply_release(rt.revision(), "fixture", action, true)
    }
    fn staged(&self) -> Runtime {
        let mut rt = self.open();
        assert_eq!(self.install(&mut rt)["sha256"], self.prior);
        self.apply(&mut rt, ReleaseAction::Check).unwrap();
        self.apply(&mut rt, ReleaseAction::Download).unwrap();
        rt
    }
}

fn action(rt: &mut Runtime, name: &str) -> Value {
    rt.dispatch(
        serde_json::from_value(
            json!({"action":name,"serviceId":"fixture","generation":rt.revision(),"offline":true}),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn real_managed_update_stops_then_restarts_only_confirmed_target() {
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    let old = action(&mut rt, "start")["pid"].as_u64().unwrap();
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    let key = hash("managed positive");
    let result = rt
        .apply_managed_update(
            rt.revision(),
            &key,
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true,
            },
        )
        .unwrap();
    assert_eq!(result["status"], "succeeded");
    let new = action(&mut rt, "status")["pid"].as_u64().unwrap();
    assert_ne!(old, new);
    let generation = rt.revision();
    assert_eq!(
        rt.apply_managed_update(
            0,
            &key,
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .unwrap(),
        result
    );
    assert_eq!(rt.revision(), generation);
    assert_eq!(action(&mut rt, "status")["pid"], new);
    action(&mut rt, "stop");
    drop(rt);
    let rt = f.open();
    assert_eq!(
        rt.managed_update_result(&key, "fixture", &binding)
            .unwrap()
            .unwrap(),
        result
    );
}
#[test]
fn changed_candidate_receipt_denies_before_touching_the_old_owner() {
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    let old = action(&mut rt, "start")["pid"].clone();
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    fs::write(&f.new_command, b"changed candidate").unwrap();
    let receipt = f
        .new_command
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("receipt.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    value["files"][f.new_command.file_name().unwrap().to_str().unwrap()] =
        json!(hash(b"changed candidate"));
    fs::write(receipt, serde_json::to_vec(&value).unwrap()).unwrap();
    let before = rt.revision();
    assert!(
        rt.apply_managed_update(
            before,
            &hash("changed receipt"),
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .is_err()
    );
    assert_eq!(rt.revision(), before);
    assert_eq!(action(&mut rt, "status")["pid"], old);
    action(&mut rt, "stop");
}

#[test]
fn workspace_capacity_refuses_before_stopping_the_prior_owner() {
    let f = Fixture::new("install", true, false, false);
    drop(f.staged());
    let mut ws = Workspace::open(&f.root).unwrap();
    ws.commit(
        ws.generation().unwrap(),
        vec![Change::put(
            "fixture-capacity",
            json!({"rows":vec!["x".repeat(3000);68]}),
        )],
    )
    .unwrap();
    drop(ws);
    let mut rt = f.open();
    let old = action(&mut rt, "start")["pid"].clone();
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    let before = rt.revision();
    assert!(
        rt.apply_managed_update(
            before,
            &hash("full workspace"),
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .is_err()
    );
    assert_eq!(rt.revision(), before);
    assert_eq!(action(&mut rt, "status")["pid"], old);
    action(&mut rt, "stop");
}

#[test]
fn failed_new_process_restores_verified_prior_selection_and_running_state() {
    let f = Fixture::new("install", true, false, false);
    fail_candidate(&f);
    let mut rt = f.staged();
    let old = action(&mut rt, "start")["pid"].clone();
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    let result = rt
        .apply_managed_update(
            rt.revision(),
            &hash("restore failed new launch"),
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true,
            },
        )
        .unwrap();
    assert_eq!(result["status"], "restored");
    assert_eq!(result["restarted"], true);
    let status = action(&mut rt, "status");
    assert_eq!(status["running"], true);
    assert_ne!(status["pid"], old);
    assert_eq!(fs::read(&f.old_command).unwrap(), f.bytes);
    action(&mut rt, "stop");
    drop(rt);
    let ws = Workspace::open(&f.root).unwrap();
    assert_eq!(
        ws.read("lifecycle-v1").unwrap().unwrap()["installed"]["fixture"],
        f.prior
    );
    assert_eq!(
        ws.read("service-releases-v1").unwrap().unwrap()["fixture"]["pending"]["sha256"],
        f.next
    );
}

fn managed_pause(phase: &str) {
    if std::env::var("MANAGED_PAUSE").ok().as_deref() == Some(phase) {
        println!("MANAGED_PAUSED");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
}
#[test]
fn interrupted_managed_worker() {
    let Ok(root) = std::env::var("MANAGED_ROOT") else {
        return;
    };
    let generated = Path::new(&root).parent().unwrap();
    assert!(
        generated
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("lasso-update-policy-")
    );
    assert_eq!(
        fs::read(generated.join("UPDATE-POLICY-FIXTURE")).unwrap(),
        b"generated-update-policy-v1\n"
    );
    let catalog = std::env::var("MANAGED_CATALOG").unwrap();
    let mut rt = Runtime::open(Path::new(&root), Path::new(&catalog), &tool("custodian")).unwrap();
    action(&mut rt, "start");
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    fs::write(generated.join("managed-binding"), &binding).unwrap();
    rt.observe(managed_pause);
    rt.apply_managed_update(
        rt.revision(),
        &hash("managed crash"),
        "fixture",
        &binding,
        &hash("request"),
        ManagedUpdateOptions {
            force: false,
            restart: true,
        },
    )
    .unwrap();
}
#[test]
fn owner_loss_at_each_managed_phase_never_relaunches_uncertain_custody() {
    for phase in [
        "managed_prepared",
        "managed_stopped",
        "managed_installed",
        "managed_restarting",
        "owned_readiness_proven",
        "operation_recorded",
    ] {
        let f = Fixture::new("install", true, false, false);
        drop(f.staged());
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "interrupted_managed_worker",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("MANAGED_ROOT", &f.root)
            .env("MANAGED_CATALOG", &f.catalog)
            .env("MANAGED_PAUSE", phase)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.contains("MANAGED_PAUSED") {
                    let _ = tx.send(());
                    break;
                }
            }
        });
        let paused = rx.recv_timeout(Duration::from_secs(20)).is_ok();
        let _ = child.kill();
        child.wait().unwrap();
        reader.join().unwrap();
        assert!(paused, "phase not reached: {phase}");
        let binding = fs::read_to_string(f.root.parent().unwrap().join("managed-binding")).unwrap();
        let mut rt = f.open();
        let result = rt
            .managed_update_result(&hash("managed crash"), "fixture", &binding)
            .unwrap()
            .unwrap();
        if phase == "operation_recorded" {
            assert_eq!(result["status"], "succeeded");
            assert_eq!(action(&mut rt, "status")["running"], true);
            action(&mut rt, "stop");
        } else {
            assert_eq!(result["status"], "uncertain");
            assert!(result["restarted"].is_null());
            assert_eq!(action(&mut rt, "status")["running"], false);
        }
    }
}

static CORRUPT_PRIOR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
fn corrupt_prior_after_stop(phase: &str) {
    if phase == "managed_stopped" {
        fs::write(CORRUPT_PRIOR.get().unwrap(), b"corrupt prior").unwrap();
    }
}
#[test]
fn known_stopped_failure_is_distinct_from_uncertain_owner_loss() {
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    action(&mut rt, "start");
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    CORRUPT_PRIOR.set(f.old_command.clone()).unwrap();
    rt.observe(corrupt_prior_after_stop);
    let key = hash("known stopped failure");
    let result = rt
        .apply_managed_update(
            rt.revision(),
            &key,
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true,
            },
        )
        .unwrap();
    assert_eq!(result["status"], "failed");
    assert_eq!(action(&mut rt, "status")["running"], false);
    drop(rt);
    let mut rt = f.open();
    assert_eq!(action(&mut rt, "status")["running"], false);
    assert_eq!(
        rt.managed_update_result(&key, "fixture", &binding)
            .unwrap()
            .unwrap(),
        result
    );
}

fn fail_candidate(f: &Fixture) {
    let failed = fs::read(env!("CARGO_BIN_EXE_lasso-native")).unwrap();
    fs::write(&f.new_command, &failed).unwrap();
    let receipt = f
        .new_command
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("receipt.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    value["files"][f.new_command.file_name().unwrap().to_str().unwrap()] = json!(hash(&failed));
    fs::write(receipt, serde_json::to_vec(&value).unwrap()).unwrap();
}

#[test]
fn rollback_never_touches_an_unrelated_live_service() {
    let f = Fixture::new("install", true, false, false);
    fs::create_dir_all(f.catalog.join("other")).unwrap();
    fs::write(
        f.catalog.join("other/service.json"),
        json!({"id":"other","name":"Other","executable":tool("fixture"),"args":["sleep"]})
            .to_string(),
    )
    .unwrap();
    fail_candidate(&f);
    let mut rt = f.staged();
    let other = rt
        .dispatch(
            serde_json::from_value(
                json!({"action":"start","serviceId":"other","generation":rt.revision()}),
            )
            .unwrap(),
        )
        .unwrap()["pid"]
        .clone();
    action(&mut rt, "start");
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    assert_eq!(
        rt.apply_managed_update(
            rt.revision(),
            &hash("unrelated rollback"),
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .unwrap()["status"],
        "restored"
    );
    let after = rt
        .dispatch(serde_json::from_value(json!({"action":"status","serviceId":"other"})).unwrap())
        .unwrap();
    assert_eq!(after["pid"], other);
    assert_eq!(after["running"], true);
    action(&mut rt, "stop");
    rt.dispatch(
        serde_json::from_value(
            json!({"action":"stop","serviceId":"other","generation":rt.revision()}),
        )
        .unwrap(),
    )
    .unwrap();
}
#[test]
fn managed_mode_override_still_stops_owner_and_respects_explicit_no_restart() {
    let f = Fixture::new("notify", true, false, false);
    let mut rt = f.staged();
    action(&mut rt, "start");
    assert!(rt.managed_update_binding("fixture", false, false).is_err());
    let binding = rt.managed_update_binding("fixture", true, false).unwrap();
    let result = rt
        .apply_managed_update(
            rt.revision(),
            &hash("forced managed no restart"),
            "fixture",
            &binding,
            &hash("request"),
            ManagedUpdateOptions {
                force: true,
                restart: false,
            },
        )
        .unwrap();
    assert_eq!(result["status"], "succeeded");
    assert_eq!(result["restarted"], false);
    assert_eq!(action(&mut rt, "status")["running"], false);
    drop(rt);
    let mut rt = f.open();
    assert_eq!(action(&mut rt, "status")["running"], false);
}

#[test]
fn dependency_targets_and_hook_declaration_drift_never_gain_managed_authority() {
    for dependent in [false, true] {
        let f = Fixture::new("install", true, false, false);
        fs::create_dir_all(f.catalog.join("other")).unwrap();
        let mut other =
            json!({"id":"other","name":"Other","executable":tool("fixture"),"args":["sleep"]});
        if dependent {
            other["depend_on"] = json!(["fixture"]);
        } else {
            let file = f.catalog.join("fixture/service.json");
            let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            value["depend_on"] = json!(["other"]);
            fs::write(file, value.to_string()).unwrap();
        }
        fs::write(f.catalog.join("other/service.json"), other.to_string()).unwrap();
        let mut rt = f.staged();
        let before = action(&mut rt, "start")["pid"].clone();
        let generation = rt.revision();
        assert!(rt.managed_update_binding("fixture", true, true).is_err());
        assert_eq!(rt.revision(), generation);
        assert_eq!(action(&mut rt, "status")["pid"], before);
        action(&mut rt, "stop");
    }
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    let before = action(&mut rt, "start")["pid"].clone();
    let file = f.catalog.join("fixture/service.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    value["hooks"] = json!({});
    fs::write(file, value.to_string()).unwrap();
    let generation = rt.revision();
    assert!(rt.managed_update_binding("fixture", true, true).is_err());
    assert_eq!(rt.revision(), generation);
    assert_eq!(action(&mut rt, "status")["pid"], before);
    action(&mut rt, "stop");
}

static PRESTOP_DRIFT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
fn drift_after_managed_prepare(phase: &str) {
    if phase == "managed_prepared" {
        let file = PRESTOP_DRIFT.get().unwrap();
        let mut value: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        value["name"] = json!("Changed declaration");
        fs::write(file, value.to_string()).unwrap();
    }
}
#[test]
fn pre_stop_refusal_restores_original_intent_and_never_leaves_prepared_replay() {
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    let old = action(&mut rt, "start")["pid"].clone();
    let file = f.catalog.join("fixture/service.json");
    let original = fs::read(&file).unwrap();
    PRESTOP_DRIFT.set(file.clone()).unwrap();
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    let key = hash("prestop refused");
    let request = hash("request");
    rt.observe(drift_after_managed_prepare);
    let result = rt
        .apply_managed_update(
            rt.revision(),
            &key,
            "fixture",
            &binding,
            &request,
            ManagedUpdateOptions {
                force: false,
                restart: true,
            },
        )
        .unwrap();
    assert_eq!(result["status"], "refused");
    assert_eq!(result["restarted"], false);
    assert_eq!(action(&mut rt, "status")["pid"], old);
    assert_eq!(
        rt.managed_request_result(&key, "fixture", &request)
            .unwrap()
            .unwrap(),
        result
    );
    fs::write(file, original).unwrap();
    assert!(rt.managed_update_binding("fixture", false, true).is_ok());
    let before = rt.revision();
    assert_eq!(
        rt.apply_managed_update(
            before,
            &key,
            "fixture",
            &binding,
            &request,
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .unwrap(),
        result
    );
    assert_eq!(rt.revision(), before);
    assert_eq!(action(&mut rt, "status")["pid"], old);
    action(&mut rt, "stop");
}
static FINAL_STATE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static FINAL_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn fail_final_commit(phase: &str) {
    use std::sync::atomic::Ordering;
    if phase == "managed_finalizing" {
        FINAL_ARMED.store(true, Ordering::SeqCst);
    }
    if phase == "persistence:CandidateSynced" && FINAL_ARMED.swap(false, Ordering::SeqCst) {
        fs::create_dir(FINAL_STATE.get().unwrap().join("journal.json")).unwrap();
    }
}
#[test]
fn failed_final_persist_never_replays_uncommitted_success_in_the_same_owner() {
    let f = Fixture::new("install", true, false, false);
    let file = f.catalog.join("fixture/service.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["autostart"] = json!(true);
    fs::write(file, manifest.to_string()).unwrap();
    let mut rt = f.staged();
    rt.apply_runtime(rt.revision(), RuntimeAction::SetAutostart(true), &[])
        .unwrap();
    action(&mut rt, "start");
    let state = f.root.join(".service-lasso/native-state");
    FINAL_STATE.set(state.clone()).unwrap();
    let binding = rt.managed_update_binding("fixture", false, true).unwrap();
    let key = hash("final persist failure");
    let request = hash("request");
    rt.observe(fail_final_commit);
    assert!(
        rt.apply_managed_update(
            rt.revision(),
            &key,
            "fixture",
            &binding,
            &request,
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .is_err()
    );
    assert!(rt.managed_update_result(&key, "fixture", &binding).is_err());
    assert!(
        rt.managed_request_result(&key, "fixture", &request)
            .is_err()
    );
    assert!(
        rt.apply_managed_update(
            rt.revision(),
            &key,
            "fixture",
            &binding,
            &request,
            ManagedUpdateOptions {
                force: false,
                restart: true
            }
        )
        .is_err()
    );
    let durable: Value =
        serde_json::from_slice(&fs::read(state.join("state.json")).unwrap()).unwrap();
    assert_ne!(
        durable["documents"]["managed-updates-v1"][&key]["phase"],
        "succeeded"
    );
    drop(rt);
    fs::remove_dir(state.join("journal.json")).unwrap();
    let mut rt = f.open();
    let result = rt
        .managed_update_result(&key, "fixture", &binding)
        .unwrap()
        .unwrap();
    assert_eq!(result["status"], "uncertain");
    assert!(result["restarted"].is_null());
    assert!(
        rt.managed_request_result(&key, "fixture", &request)
            .is_err()
    );
    assert_eq!(action(&mut rt, "status")["running"], false);
    drop(rt);
    let mut ws = Workspace::open(&f.root).unwrap();
    let mut lifecycle = ws.read("lifecycle-v1").unwrap().unwrap();
    lifecycle["phase"] = json!("stopped");
    lifecycle["suspended"] = json!([]);
    ws.commit(
        ws.generation().unwrap(),
        vec![Change::put("lifecycle-v1", lifecycle)],
    )
    .unwrap();
    drop(ws);
    let mut rt = f.open();
    rt.apply_startup().unwrap();
    assert_eq!(action(&mut rt, "status")["running"], false);
}

static AUTHORITY_PHASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static AUTHORITY_CURRENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
fn lose_authority_at_managed_boundary(phase: &str) {
    let observed = match phase {
        "managed_prepared" => 1,
        "managed_stopped" => 2,
        "managed_installed" => 3,
        "managed_restarting" => 4,
        "managed_finalizing" => 5,
        _ => 0,
    };
    if observed != 0 && AUTHORITY_PHASE.load(std::sync::atomic::Ordering::SeqCst) == observed {
        AUTHORITY_CURRENT.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
#[test]
fn revoked_authority_refuses_each_new_effect_but_commits_owned_terminal_facts() {
    use std::sync::atomic::Ordering::SeqCst;
    for phase in 1..=5 {
        let f = Fixture::new("install", true, false, false);
        let mut rt = f.staged();
        let old = action(&mut rt, "start")["pid"].clone();
        let binding = rt.managed_update_binding("fixture", false, true).unwrap();
        let key = hash(format!("authority loss {phase}"));
        let request = hash("request");
        AUTHORITY_PHASE.store(phase, SeqCst);
        AUTHORITY_CURRENT.store(true, SeqCst);
        rt.observe(lose_authority_at_managed_boundary);
        let result = rt
            .apply_managed_update_checked(
                rt.revision(),
                &key,
                "fixture",
                &binding,
                &request,
                ManagedUpdateOptions {
                    force: false,
                    restart: true,
                },
                &|| AUTHORITY_CURRENT.load(SeqCst),
            )
            .unwrap();
        assert!(!AUTHORITY_CURRENT.load(SeqCst));
        let expected = if phase == 1 {
            "refused"
        } else if phase == 5 {
            "succeeded"
        } else {
            "failed"
        };
        assert_eq!(result["status"], expected);
        let state = action(&mut rt, "status");
        if phase == 1 {
            assert_eq!(state["pid"], old);
        } else if phase == 5 {
            assert_ne!(state["pid"], old);
            assert_eq!(state["running"], true);
        } else {
            assert_eq!(state["running"], false);
            assert!(state["pid"].is_null());
        }
        assert_eq!(
            rt.managed_request_result(&key, "fixture", &request)
                .unwrap()
                .unwrap(),
            result
        );
        action(&mut rt, "stop");
        drop(rt);
        let reopened = f.open();
        assert_eq!(
            reopened
                .managed_request_result(&key, "fixture", &request)
                .unwrap()
                .unwrap(),
            result
        );
    }
}

#[test]
fn occupied_doctor_or_command_custody_preserves_the_managed_prior_owner() {
    use lasso_native::runtime::{CommandInput, CommandOrigin};
    for doctor in [false, true] {
        let f = Fixture::new("install", true, false, false);
        let other = f.catalog.join("other");
        fs::create_dir(&other).unwrap();
        let program = tool("fixture");
        let mut manifest = json!({"id":"other","name":"Other","executable":program});
        if doctor {
            manifest["doctor"] = json!({"enabled":true,"steps":[{"name":"held","command":program,"args":["sleep"],"timeoutSeconds":15}]});
        } else {
            manifest["actions"] = json!({"hold":{"mode":"command","args":["sleep"],"requiresConfirmation":true,"timeoutSeconds":15,"nativeSubcommandsSha256":hash(fs::read(&program).unwrap())}});
        }
        fs::write(other.join("service.json"), manifest.to_string()).unwrap();
        let mut rt = f.staged();
        let old = action(&mut rt, "start")["pid"].clone();
        let owner = hash("other owner");
        let key = hash("other work");
        let mut run = if doctor {
            let binding = rt.doctor_binding("other").unwrap();
            let mut run = rt
                .begin_doctor(rt.revision(), "other", &binding, &key, &owner)
                .unwrap();
            assert!(rt.poll_doctor(&mut run).unwrap().is_none());
            Some(run)
        } else {
            rt.claim_command(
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
            None
        };
        assert!(rt.managed_update_binding("fixture", false, true).is_err());
        assert_eq!(action(&mut rt, "status")["pid"], old);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        if let Some(run) = run.as_mut() {
            run.request_cancel();
            while rt.poll_doctor(run).unwrap().is_none() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
        } else {
            rt.cancel_command(&owner, &key).unwrap();
            while rt.command_occupies_service("other") {
                rt.poll_commands().unwrap();
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(rt.managed_update_binding("fixture", false, true).is_ok());
        assert_eq!(action(&mut rt, "status")["pid"], old);
        action(&mut rt, "stop");
    }
}

#[test]
fn late_authority_refusal_precedes_terminate_and_install_without_restoration() {
    for fail_at in [3, 5] {
        let f = Fixture::new("install", true, false, false);
        let mut rt = f.staged();
        let old = action(&mut rt, "start")["pid"].clone();
        let binding = rt.managed_update_binding("fixture", false, true).unwrap();
        let calls = std::cell::Cell::new(0);
        let key = hash(format!("late authority {fail_at}"));
        let result = rt
            .apply_managed_update_checked(
                rt.revision(),
                &key,
                "fixture",
                &binding,
                &hash("request"),
                ManagedUpdateOptions {
                    force: false,
                    restart: true,
                },
                &|| {
                    let n = calls.get() + 1;
                    calls.set(n);
                    n < fail_at
                },
            )
            .unwrap();
        assert_eq!(calls.get(), fail_at);
        let state = action(&mut rt, "status");
        if fail_at == 3 {
            assert_eq!(result["status"], "refused");
            assert_eq!(state["pid"], old);
        } else {
            assert_eq!(result["status"], "failed");
            assert_eq!(state["running"], false);
            assert!(state["pid"].is_null());
        }
        let snapshot: Value = serde_json::from_slice(
            &fs::read(f.root.join(".service-lasso/native-state/state.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            snapshot["documents"]["lifecycle-v1"]["installed"]["fixture"],
            f.prior
        );
        assert_eq!(
            snapshot["documents"]["lifecycle-v1"]["launches"]["fixture"],
            1
        );
        action(&mut rt, "stop");
    }
}
