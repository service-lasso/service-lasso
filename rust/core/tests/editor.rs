use lasso_native::runtime::{Runtime, prepare_catalog};
use serde_json::{Value as V, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU8, Ordering},
};
fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-{name}{}",
        std::env::consts::EXE_SUFFIX
    ))
}
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    source: PathBuf,
    catalog: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        drop(lasso_state::create_private_workspace(&root).unwrap());
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("demo")).unwrap();
        fs::write(source.join("demo/service.json"),json!({"id":"demo","name":"Before","description":"Editor fixture","executable":tool("fixture"),"args":["sleep"]}).to_string()).unwrap();
        let catalog = dir.path().join("catalog");
        Self {
            _dir: dir,
            root,
            source,
            catalog,
        }
    }
    fn prepare(&self) {
        prepare_catalog(&self.source, &self.catalog, &self.root).unwrap();
    }
    fn open(&self) -> anyhow::Result<Runtime> {
        Runtime::open_writable(&self.root, &self.catalog, &tool("custodian"))
    }
    fn body(rt: &Runtime) -> V {
        let doc = rt.config_document("demo").unwrap();
        let mut content: V = serde_json::from_str(doc["content"].as_str().unwrap()).unwrap();
        content["name"] = json!("After");
        json!({"content":content.to_string(),"expectedRevision":doc["revision"],"expectedHash":doc["hash"],"actor":"private-actor","reason":"private-reason"})
    }
}
#[test]
fn editor_cas_replay_backup_and_stopped_runtime_are_real() {
    let f = Fixture::new();
    f.prepare();
    assert!(Runtime::open(&f.root, &f.catalog, &tool("custodian")).is_err());
    let mut rt = f.open().unwrap();
    assert!(f.open().is_err());
    let before = rt.config_document("demo").unwrap();
    let body = Fixture::body(&rt);
    let key = "1".repeat(64);
    let (status, saved) = rt.save_config_document("demo", &body, Some(&key)).unwrap();
    assert_eq!(status, 200);
    assert_eq!(saved["backup"]["content"], before["content"]);
    assert_eq!(saved["backup"]["previousHash"], before["hash"]);
    assert_eq!(
        rt.save_config_document("demo", &body, Some(&key)).unwrap(),
        (200, saved.clone())
    );
    let current = rt.config_document("demo").unwrap();
    assert_eq!(current["backupCount"], 1);
    assert_ne!(current["hash"], before["hash"]);
    for private in ["private-actor", "private-reason"] {
        assert!(!saved.to_string().contains(private));
    }
    let bytes = fs::read(f.catalog.join("demo/service.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<V>(&bytes).unwrap()["name"],
        "After"
    );
    assert_eq!(
        serde_json::from_slice::<V>(&fs::read(f.source.join("demo/service.json")).unwrap())
            .unwrap()["name"],
        "Before"
    );
    let other = "2".repeat(64);
    assert_eq!(
        rt.save_config_document("demo", &body, Some(&other))
            .unwrap()
            .0,
        409
    );
    let mut stale = Fixture::body(&rt);
    stale["expectedHash"] = before["hash"].clone();
    assert_eq!(
        rt.save_config_document("demo", &stale, Some(&other))
            .unwrap()
            .0,
        409
    );
    let mut changed = body.clone();
    changed["content"] = json!("{}");
    assert_eq!(
        rt.save_config_document("demo", &changed, Some(&key))
            .unwrap()
            .0,
        409
    );
    let mut injected = Fixture::body(&rt);
    let mut value: V = serde_json::from_str(injected["content"].as_str().unwrap()).unwrap();
    value["env"] = json!({"PASSWORD":"fixture-secret-value"});
    injected["content"] = json!(value.to_string());
    let rejected = rt
        .save_config_document("demo", &injected, Some(&other))
        .unwrap();
    assert_eq!(rejected.0, 400);
    assert!(!rejected.1.to_string().contains("fixture-secret-value"));
    let mut injected = Fixture::body(&rt);
    let mut value: V = serde_json::from_str(injected["content"].as_str().unwrap()).unwrap();
    value["executable"] = json!("untrusted-command");
    injected["content"] = json!(value.to_string());
    assert_eq!(
        rt.save_config_document("demo", &injected, Some(&other))
            .unwrap()
            .0,
        400
    );
    rt.dispatch(
        serde_json::from_value(
            json!({"action":"start","serviceId":"demo","generation":rt.revision()}),
        )
        .unwrap(),
    )
    .unwrap();
    let active = Fixture::body(&rt);
    assert_eq!(
        rt.save_config_document("demo", &active, Some(&other))
            .unwrap()
            .0,
        409
    );
    rt.shutdown().unwrap();
    drop(rt);
    let mut rt = f.open().unwrap();
    assert_eq!(rt.config_document("demo").unwrap()["hash"], current["hash"]);
    assert_eq!(
        rt.save_config_document("demo", &body, Some(&key)).unwrap(),
        (200, saved)
    );
    assert_eq!(rt.config_document("demo").unwrap()["backupCount"], 1);
    rt.shutdown().unwrap();
}
#[test]
fn editor_never_adopts_ordinary_foreign_or_existing_inputs() {
    let f = Fixture::new();
    assert!(f.open().is_err());
    assert!(!f.source.join(".service-lasso").exists());
    let mut readonly = Runtime::open(&f.root, &f.source, &tool("custodian")).unwrap();
    assert!(readonly.config_document("demo").is_err());
    assert_eq!(
        readonly
            .save_config_document("demo", &json!({}), None)
            .unwrap()
            .0,
        409
    );
    readonly.shutdown().unwrap();
    drop(readonly);
    assert!(prepare_catalog(&f.source, &f.catalog, &f.root).is_err());
    assert!(!f.catalog.exists());
    let f = Fixture::new();
    fs::create_dir(&f.catalog).unwrap();
    fs::write(f.catalog.join("foreign"), b"keep").unwrap();
    assert!(prepare_catalog(&f.source, &f.catalog, &f.root).is_err());
    assert_eq!(fs::read(f.catalog.join("foreign")).unwrap(), b"keep");
    let f = Fixture::new();
    f.prepare();
    let other = f._dir.path().join("other");
    drop(lasso_state::create_private_workspace(&other).unwrap());
    assert!(Runtime::open_writable(&other, &f.catalog, &tool("custodian")).is_err());
}
static FAULT: AtomicU8 = AtomicU8::new(0);
static FAULT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn interrupt(phase: &str) {
    let stage = match phase {
        "catalog_prepared" => 1,
        "catalog_staged" => 2,
        "catalog_published" => 3,
        "catalog_accepted" => 4,
        "catalog_receipted" => 5,
        "removal_prepared" => 6,
        "removal_detached" => 7,
        _ => 0,
    };
    if stage > 0 && FAULT.load(Ordering::SeqCst) == stage {
        panic!("controlled publication interruption");
    }
}
#[test]
fn editor_recovers_every_publication_boundary_without_repeating_effects() {
    let _guard = FAULT_LOCK.lock().unwrap();
    for stage in 1..=5 {
        let f = Fixture::new();
        f.prepare();
        let mut rt = f.open().unwrap();
        let before = rt.config_document("demo").unwrap();
        let body = Fixture::body(&rt);
        let key = "3".repeat(64);
        rt.observe(interrupt);
        FAULT.store(stage, Ordering::SeqCst);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = rt.save_config_document("demo", &body, Some(&key));
            }))
            .is_err()
        );
        FAULT.store(0, Ordering::SeqCst);
        drop(rt);
        let mut rt = f.open().unwrap();
        assert!(!f.catalog.join("demo/service.pending.json").exists());
        let doc = rt.config_document("demo").unwrap();
        assert_eq!(doc["backupCount"], 1);
        let replay = rt.save_config_document("demo", &body, Some(&key)).unwrap();
        assert_eq!(replay.0, if stage <= 2 { 409 } else { 200 });
        assert_eq!(
            serde_json::from_str::<V>(doc["content"].as_str().unwrap()).unwrap()["name"],
            if stage <= 2 { "Before" } else { "After" }
        );
        if stage <= 2 {
            assert_eq!(doc["hash"], before["hash"]);
            let retry = Fixture::body(&rt);
            assert_eq!(
                rt.save_config_document("demo", &retry, Some(&"4".repeat(64)))
                    .unwrap()
                    .0,
                200
            );
        }
        rt.shutdown().unwrap();
    }
}
#[test]
fn editor_refuses_divergent_publication_without_overwriting_input() {
    let _guard = FAULT_LOCK.lock().unwrap();
    let f = Fixture::new();
    f.prepare();
    let mut rt = f.open().unwrap();
    let body = Fixture::body(&rt);
    rt.observe(interrupt);
    FAULT.store(3, Ordering::SeqCst);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = rt.save_config_document("demo", &body, Some(&"5".repeat(64)));
        }))
        .is_err()
    );
    FAULT.store(0, Ordering::SeqCst);
    drop(rt);
    let file = f.catalog.join("demo/service.json");
    let changed = json!({"id":"demo","name":"Foreign"}).to_string();
    fs::write(&file, &changed).unwrap();
    assert!(f.open().is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), changed);
}

#[cfg(unix)]
#[test]
fn editor_refuses_redirected_documents_and_ambiguous_native_generations() {
    let _guard = FAULT_LOCK.lock().unwrap();
    let f = Fixture::new();
    f.prepare();
    let mut rt = f.open().unwrap();
    let body = Fixture::body(&rt);
    rt.observe(interrupt);
    FAULT.store(1, Ordering::SeqCst);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = rt.save_config_document("demo", &body, Some(&"6".repeat(64)));
        }))
        .is_err()
    );
    FAULT.store(0, Ordering::SeqCst);
    drop(rt);
    let target = f.catalog.join("demo/service.json");
    let original = f.catalog.join("demo/original.json");
    fs::rename(&target, &original).unwrap();
    std::os::unix::fs::symlink(&original, &target).unwrap();
    assert!(f.open().is_err());
    fs::remove_file(&target).unwrap();
    fs::rename(&original, &target).unwrap();
    let mut workspace = lasso_state::Workspace::open(&f.root).unwrap();
    workspace
        .commit(
            workspace.generation().unwrap(),
            vec![lasso_state::Change::put("unrelated", json!(true))],
        )
        .unwrap();
    drop(workspace);
    assert!(f.open().is_err());
    assert_eq!(
        serde_json::from_slice::<V>(&fs::read(target).unwrap()).unwrap()["name"],
        "Before"
    );
}

#[test]
fn editor_refuses_a_divergent_pending_stage_without_deleting_it() {
    let _guard = FAULT_LOCK.lock().unwrap();
    let f = Fixture::new();
    f.prepare();
    let mut rt = f.open().unwrap();
    let body = Fixture::body(&rt);
    rt.observe(interrupt);
    FAULT.store(1, Ordering::SeqCst);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = rt.save_config_document("demo", &body, Some(&"7".repeat(64)));
        }))
        .is_err()
    );
    FAULT.store(0, Ordering::SeqCst);
    drop(rt);
    let stage = f.catalog.join("demo/service.pending.json");
    fs::write(&stage, b"foreign stage").unwrap();
    assert!(f.open().is_err());
    assert_eq!(fs::read(stage).unwrap(), b"foreign stage");
    assert_eq!(
        serde_json::from_slice::<V>(&fs::read(f.catalog.join("demo/service.json")).unwrap())
            .unwrap()["name"],
        "Before"
    );
}

#[test]
fn restore_recovers_original_bytes_at_every_publication_boundary() {
    let _guard = FAULT_LOCK.lock().unwrap();
    for stage in 1..=5 {
        let f = Fixture::new();
        f.prepare();
        let mut rt = f.open().unwrap();
        let original = rt.config_document("demo").unwrap();
        let edit = Fixture::body(&rt);
        assert_eq!(
            rt.save_config_document("demo", &edit, Some(&"a".repeat(64)))
                .unwrap()
                .0,
            200
        );
        let changed = rt.config_document("demo").unwrap();
        let plan = json!({"revisionId":changed["revisions"][0]["id"],"backupHash":original["hash"],"currentHash":changed["hash"]});
        rt.observe(interrupt);
        FAULT.store(stage, Ordering::SeqCst);
        let key = "b".repeat(64);
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rt.restore_config("demo", &plan, &key)
        }));
        FAULT.store(0, Ordering::SeqCst);
        assert!(interrupted.is_err());
        drop(rt);
        let mut rt = f.open().unwrap();
        let actual = rt.config_document("demo").unwrap();
        let expected = if stage < 3 { &changed } else { &original };
        assert_eq!(actual["hash"], expected["hash"]);
        assert_eq!(actual["content"], expected["content"]);
        assert!(rt.restore_config("demo", &plan, &key).is_err());
        assert_eq!(actual, rt.config_document("demo").unwrap());
        rt.shutdown().unwrap();
    }
}
#[cfg(unix)]
#[test]
fn retained_registration_has_one_owner_across_interruptions() {
    let _guard = FAULT_LOCK.lock().unwrap();
    for stage in [0, 6, 7] {
        let f = Fixture::new();
        f.prepare();
        let mut rt = f.open().unwrap();
        let key = "e".repeat(64);
        let original = f.catalog.join("demo/service.json");
        let retained = f.catalog.join(format!(
            ".service-lasso-removed/service-{key}/service/service.json"
        ));
        let bytes = fs::read(&original).unwrap();
        let revision = rt.removal_revision("demo").unwrap();
        rt.observe(interrupt);
        FAULT.store(stage, Ordering::SeqCst);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rt.detach_registration("demo", &revision, &key)
        }));
        FAULT.store(0, Ordering::SeqCst);
        if stage == 0 {
            result.unwrap().unwrap();
        } else {
            assert!(result.is_err());
        }
        drop(rt);
        let mut reopened = f.open().unwrap();
        assert_eq!(original.exists(), stage == 6);
        assert_eq!(retained.exists(), stage != 6);
        assert_eq!(
            fs::read(if stage == 6 { original } else { retained }).unwrap(),
            bytes
        );
        assert_eq!(reopened.config_document("demo").is_ok(), stage == 6);
        if stage != 6 {
            assert!(
                reopened
                    .detach_registration("demo", &revision, &key)
                    .is_err()
            );
        }
        assert!(f.source.join("demo/service.json").exists());
    }
}
#[cfg(unix)]
#[test]
fn removal_refuses_replacement_aliases_and_foreign_custody() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    for attack in 0..7 {
        let f = Fixture::new();
        f.prepare();
        let mut rt = f.open().unwrap();
        let key = "e".repeat(64);
        let revision = rt.removal_revision("demo").unwrap();
        let service = f.catalog.join("demo");
        let file = service.join("service.json");
        let bytes = fs::read(&file).unwrap();
        let vault = f.catalog.join(".service-lasso-removed");
        let other = f.source.join("other");
        match attack {
            0 => {
                fs::rename(&file, &other).unwrap();
                fs::copy(&other, &file).unwrap();
            }
            1 => {
                fs::rename(&service, &other).unwrap();
                fs::create_dir(&service).unwrap();
                fs::set_permissions(&service, fs::Permissions::from_mode(0o700)).unwrap();
                fs::rename(other.join("service.json"), &file).unwrap();
            }
            2 => fs::hard_link(&file, &other).unwrap(),
            3 => fs::write(service.join("data"), "private").unwrap(),
            4 => symlink(&f.source, &vault).unwrap(),
            5 => {
                fs::create_dir(&vault).unwrap();
                fs::set_permissions(&vault, fs::Permissions::from_mode(0o755)).unwrap();
            }
            _ => {
                fs::create_dir(&vault).unwrap();
                fs::set_permissions(&vault, fs::Permissions::from_mode(0o700)).unwrap();
                fs::create_dir(vault.join(format!("service-{key}"))).unwrap();
            }
        }
        assert!(
            rt.detach_registration("demo", &revision, &key).is_err(),
            "case {attack}"
        );
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert!(!f.source.join(format!("service-{key}")).exists());
    }
}
#[cfg(unix)]
#[test]
fn live_registration_cannot_be_removed() {
    let f = Fixture::new();
    f.prepare();
    let mut rt = f.open().unwrap();
    let revision = rt.removal_revision("demo").unwrap();
    rt.dispatch(
        serde_json::from_value(
            json!({"action":"start","serviceId":"demo","generation":rt.revision()}),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(rt.removal_revision("demo"), Err("service_running"));
    assert!(
        rt.detach_registration("demo", &revision, &"e".repeat(64))
            .is_err()
    );
    rt.shutdown().unwrap();
    assert!(f.catalog.join("demo/service.json").is_file());
}

#[cfg(unix)]
#[test]
fn dependents_and_baseline_services_protect_registration() {
    let f = Fixture::new();
    for id in ["dependent", "echo-service", "provider"] {
        fs::create_dir(f.source.join(id)).unwrap();
        let mut m = json!({"id":id,"name":id,"description":"fixture","executable":tool("fixture"),"args":["sleep"]});
        if id == "dependent" {
            m["depend_on"] = json!(["demo"]);
        }
        if id == "provider" {
            m["role"] = json!("provider");
        }
        fs::write(f.source.join(id).join("service.json"), m.to_string()).unwrap();
    }
    f.prepare();
    let rt = f.open().unwrap();
    assert_eq!(rt.removal_revision("demo"), Err("service_has_dependents"));
    for id in ["echo-service", "provider"] {
        assert_eq!(rt.removal_revision(id), Err("service_protected"));
    }
}
