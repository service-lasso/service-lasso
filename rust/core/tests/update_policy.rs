use lasso_catalog::{Candidate, Host, Receipt, Selection, resolve};
use lasso_native::runtime::{ReleaseAction, Runtime, inbox};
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
            // Real Installer receipts use its canonical cache root. Windows
            // canonical paths include the extended-length prefix, so generated
            // receipts must retain that exact identity as well.
            let active = fs::canonicalize(active).unwrap();
            let payload = active.join("payload");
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
#[test]
fn verified_snapshot_restore_reopen_and_real_notification_transitions() {
    let f = Fixture::new("install", true, true, false);
    let mut rt = f.open();
    assert_eq!(f.install(&mut rt)["sha256"], f.prior);
    let before = rt.inbox_counts().unwrap()["inbox"]["counts"]["byType"]["update"]
        .as_u64()
        .unwrap();
    f.apply(&mut rt, ReleaseAction::Check).unwrap();
    f.apply(&mut rt, ReleaseAction::Check).unwrap();
    assert_eq!(
        rt.inbox_counts().unwrap()["inbox"]["counts"]["byType"]["update"],
        before + 1
    );
    f.apply(&mut rt, ReleaseAction::Download).unwrap();
    f.apply(&mut rt, ReleaseAction::Download).unwrap();
    assert_eq!(
        rt.inbox_counts().unwrap()["inbox"]["counts"]["byType"]["update"],
        before + 2
    );
    f.apply(&mut rt, ReleaseAction::Install).unwrap();
    assert_eq!(f.install(&mut rt)["sha256"], f.next);
    assert_eq!(
        rt.inbox_counts().unwrap()["inbox"]["counts"]["byType"]["update"],
        before + 3
    );
    assert_ne!(
        rt.release_rollback_readiness("fixture")["status"],
        "blocked"
    );
    drop(rt);
    let mut rt = f.open();
    fs::write(&f.old_command, b"corrupt prior").unwrap();
    let revision = rt.revision();
    assert_eq!(
        rt.release_rollback_readiness("fixture")["status"],
        "blocked"
    );
    assert!(rt.restore_release(revision, "fixture").is_err());
    assert_eq!(rt.revision(), revision);
    assert_eq!(f.install(&mut rt)["sha256"], f.next);
    fs::write(&f.old_command, &f.bytes).unwrap();
    let receipt_path = f
        .old_command
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("receipt.json");
    let original_receipt = fs::read(&receipt_path).unwrap();
    let mut changed: Value = serde_json::from_slice(&original_receipt).unwrap();
    fs::write(&f.old_command, b"coherently changed cache").unwrap();
    changed["files"][f.old_command.file_name().unwrap().to_str().unwrap()] =
        json!(hash(b"coherently changed cache"));
    fs::write(&receipt_path, changed.to_string()).unwrap();
    assert_eq!(
        rt.release_rollback_readiness("fixture")["status"],
        "blocked"
    );
    assert!(rt.restore_release(rt.revision(), "fixture").is_err());
    fs::write(&f.old_command, &f.bytes).unwrap();
    fs::write(receipt_path, original_receipt).unwrap();
    rt.restore_release(rt.revision(), "fixture").unwrap();
    assert_eq!(f.install(&mut rt)["sha256"], f.prior);
    drop(rt);
    let mut rt = f.open();
    rt.restore_release(rt.revision(), "fixture").unwrap();
    assert_eq!(f.install(&mut rt)["sha256"], f.next);
}
#[test]
fn mode_window_force_and_integrity_are_independent_admission_boundaries() {
    for mode in ["notify", "install"] {
        let f = Fixture::new(mode, true, false, true);
        let mut rt = f.staged();
        assert!(f.apply(&mut rt, ReleaseAction::Install).is_err());
        assert_eq!(f.install(&mut rt)["sha256"], f.prior);
        fs::write(&f.new_command, b"corrupt staged").unwrap();
        assert!(
            rt.apply_release_with_force(
                rt.revision(),
                "fixture",
                ReleaseAction::Install,
                true,
                true
            )
            .is_err()
        );
        assert_eq!(f.install(&mut rt)["sha256"], f.prior);
        fs::write(&f.new_command, &f.bytes).unwrap();
        rt.apply_release_with_force(rt.revision(), "fixture", ReleaseAction::Install, true, true)
            .unwrap();
        assert_eq!(f.install(&mut rt)["sha256"], f.next);
    }
}
#[test]
fn force_never_changes_a_live_owner_or_its_selection() {
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    let started = rt
        .dispatch(
            serde_json::from_value(
                json!({"action":"start","serviceId":"fixture","generation":rt.revision()}),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(
        rt.apply_release_with_force(rt.revision(), "fixture", ReleaseAction::Install, true, true)
            .is_err()
    );
    let state = rt
        .dispatch(serde_json::from_value(json!({"action":"status","serviceId":"fixture"})).unwrap())
        .unwrap();
    assert_eq!(state["pid"], started["pid"]);
    assert_eq!(state["running"], true);
    rt.shutdown().unwrap();
    assert_eq!(f.install(&mut rt)["sha256"], f.prior);
}
#[test]
fn missing_and_full_inbox_preserve_release_state_without_effects() {
    let f = Fixture::new("install", false, false, false);
    let mut rt = f.open();
    let rev = rt.revision();
    assert!(f.apply(&mut rt, ReleaseAction::Check).is_err());
    assert_eq!(rt.revision(), rev);
    assert!(rt.release_status("fixture").is_none());
    drop(rt);
    let f = Fixture::new("install", true, false, false);
    drop(f.open());
    let mut ws = Workspace::open(&f.root).unwrap();
    let mut source = ws.read(inbox::KEY).unwrap().unwrap();
    source["revision"] = json!(1000);
    for i in 0..1000 {
        source["items"][i/250].as_object_mut().unwrap().insert(format!("{i:064x}"),json!({"type":"update","severity":"info","source":"updater","state":"unread","visibility":"visible"}));
    }
    ws.commit(
        ws.generation().unwrap(),
        vec![Change::put(inbox::KEY, source)],
    )
    .unwrap();
    drop(ws);
    let mut rt = f.open();
    let rev = rt.revision();
    assert!(f.apply(&mut rt, ReleaseAction::Check).is_err());
    assert_eq!(rt.revision(), rev);
    assert!(rt.release_status("fixture").is_none());
}
#[test]
fn old_reader_selection_drift_never_requalifies_a_stale_snapshot() {
    let f = Fixture::new("install", true, false, false);
    let mut rt = f.staged();
    f.apply(&mut rt, ReleaseAction::Install).unwrap();
    drop(rt);
    // Controlled representation of a previous owner updating its known documents
    // while preserving the new, unknown snapshot document unchanged.
    let mut ws = Workspace::open(&f.root).unwrap();
    let mut saved = ws.read("lifecycle-v1").unwrap().unwrap();
    let mut releases = ws.read("service-releases-v1").unwrap().unwrap();
    saved["installed"]["fixture"] = json!(f.prior);
    releases["fixture"]["active"] = Value::Null;
    ws.commit(
        ws.generation().unwrap(),
        vec![
            Change::put("lifecycle-v1", saved),
            Change::put("service-releases-v1", releases),
        ],
    )
    .unwrap();
    drop(ws);
    let mut rt = f.open();
    assert_eq!(
        rt.release_rollback_readiness("fixture")["status"],
        "blocked"
    );
    let rev = rt.revision();
    assert!(rt.restore_release(rev, "fixture").is_err());
    assert_eq!(rt.revision(), rev);
}
#[test]
fn cached_verification_is_read_only() {
    let f = Fixture::new("install", true, false, false);
    let manifest: Value =
        serde_json::from_slice(&fs::read(f.catalog.join("fixture/service.json")).unwrap()).unwrap();
    let selection: Selection = resolve(&manifest, &Host::current()).unwrap();
    let cache = f
        .root
        .join(".service-lasso/native-state/services/artifacts");
    let before = fs::read_dir(&cache).unwrap().count();
    lasso_catalog::Installer::verify_cached(&cache, &selection).unwrap();
    assert_eq!(fs::read_dir(&cache).unwrap().count(), before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&f.old_command).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
fn pause(phase: &str) {
    if std::env::var("UPDATE_PAUSE").ok().as_deref() == Some(phase) {
        println!("PAUSED");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
}
#[test]
fn interrupted_update_worker() {
    let Ok(root) = std::env::var("UPDATE_ROOT") else {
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
    let catalog = std::env::var("UPDATE_CATALOG").unwrap();
    let custodian = std::env::var("UPDATE_CUSTODIAN").unwrap();
    let mut rt =
        Runtime::open(Path::new(&root), Path::new(&catalog), Path::new(&custodian)).unwrap();
    rt.observe(pause);
    rt.apply_release(rt.revision(), "fixture", ReleaseAction::Install, true)
        .unwrap();
}
#[test]
fn interrupted_persistence_keeps_selection_snapshot_and_inbox_atomic() {
    for phase in ["CandidateSynced", "JournalSynced", "Published"] {
        let f = Fixture::new("install", true, false, false);
        drop(f.staged());
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "interrupted_update_worker",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("UPDATE_ROOT", &f.root)
            .env("UPDATE_CATALOG", &f.catalog)
            .env("UPDATE_CUSTODIAN", tool("custodian"))
            .env("UPDATE_PAUSE", format!("persistence:{phase}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.contains("PAUSED") {
                    let _ = tx.send(());
                    break;
                }
            }
        });
        let paused = rx.recv_timeout(Duration::from_secs(15)).is_ok();
        let _ = child.kill();
        child.wait().unwrap();
        reader.join().unwrap();
        assert!(paused, "persistence phase not reached");
        let mut rt = f.open();
        // The published head is the existing workspace commit point.
        let expected = if phase != "Published" {
            &f.prior
        } else {
            &f.next
        };
        assert_eq!(f.install(&mut rt)["sha256"], expected.as_str());
        let counts = rt.inbox_counts().unwrap();
        assert_eq!(
            counts["inbox"]["counts"]["byType"]["update"],
            if phase == "Published" { 3 } else { 2 }
        );
        if phase == "Published" {
            rt.restore_release(rt.revision(), "fixture").unwrap();
            assert_eq!(f.install(&mut rt)["sha256"], f.prior);
        }
    }
}
