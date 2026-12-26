use lasso_native::runtime::{Runtime, prepare_catalog};
use serde_json::json;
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
}
use lasso_native::runtime::{RegistrationClaim, registration::Selection};
use sha2::{Digest, Sha256};
fn claim() -> (RegistrationClaim, Vec<u8>) {
    let data=serde_json::to_vec(&json!({"id":"added","name":"Registered","enabled":false,"version":"1",
    "artifact":{"kind":"archive","source":{"type":"github-release","repo":"service-lasso/lasso-node","tag":"v1"},
    "platforms":{"default":{"assetName":"node.zip","archiveType":"zip","command":"node","checksum":{"algorithm":"sha256","value":"a".repeat(64)}}}}})).unwrap();
    (
        RegistrationClaim {
            actor: format!("slrc_{}", "a".repeat(64)),
            fingerprint: "b".repeat(64),
            operation: format!("sro_{}", "5".repeat(32)),
            service: "added".into(),
            selection: Selection {
                repo: "service-lasso/lasso-node".into(),
                tag: "v1".into(),
                expected_commit: "2".repeat(40),
                expected_manifest_sha256: format!("{:x}", Sha256::digest(&data)),
            },
        },
        data,
    )
}
#[test]
fn publication_reopens_with_one_exact_service_and_scoped_receipt() {
    let f = Fixture::new();
    f.prepare();
    let mut rt = f.open().unwrap();
    let (c, bytes) = claim();
    let key = "9".repeat(64);
    let rev = rt.revision();
    assert!(
        rt.register_manifest(rev + 1, &key, c.clone(), &bytes)
            .is_err()
    );
    assert!(
        rt.registration_target(&c.selection, &bytes[..bytes.len() - 1])
            .is_err()
    );
    assert_eq!(
        rt.registration_target(&c.selection, &bytes).unwrap(),
        "added"
    );
    let result = rt.register_manifest(rev, &key, c.clone(), &bytes).unwrap();
    assert_eq!(result["status"], "succeeded");
    assert!(rt.inventory.services.contains_key("added"));
    assert_eq!(
        fs::read(f.catalog.join("added/service.json")).unwrap(),
        bytes
    );
    assert!(!f.source.join("added").exists());
    drop(rt);
    let mut rt = f.open().unwrap();
    assert_eq!(
        rt.registration_operation(&c.actor, &c.operation),
        Some(result.clone())
    );
    assert_eq!(rt.registration_operation("other", &c.operation), None);
    assert!(
        rt.registration_replay(&key, "other", &c.fingerprint)
            .is_err()
    );
    assert!(rt.registration_replay(&key, &c.actor, "another").is_err());
    assert_eq!(rt.register_manifest(rev, &key, c, &bytes).unwrap(), result);
    assert_eq!(fs::read_dir(f.catalog.join("added")).unwrap().count(), 1);
}
#[test]
fn existing_directory_or_alias_is_never_adopted() {
    for name in ["added", "ADDED"] {
        let f = Fixture::new();
        f.prepare();
        let mut rt = f.open().unwrap();
        let (c, data) = claim();
        let dir = f.catalog.join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("foreign"), "preserve").unwrap();
        assert!(
            rt.register_manifest(rt.revision(), &"1".repeat(64), c, &data)
                .is_err()
        );
        assert_eq!(fs::read(dir.join("foreign")).unwrap(), b"preserve");
        assert!(!dir.join("service.json").exists());
    }
}
static STOP: AtomicU8 = AtomicU8::new(0);
fn cut(phase: &str) {
    let stage = match phase {
        "registration_prepared" => 1,
        "registration_published" => 2,
        "registration_committed" => 3,
        _ => return,
    };
    assert_ne!(
        STOP.load(Ordering::SeqCst),
        stage,
        "controlled interruption"
    );
}
#[test]
fn interrupted_publication_is_visible_and_is_never_reexecuted() {
    for stage in 1..=3 {
        let f = Fixture::new();
        f.prepare();
        let mut rt = f.open().unwrap();
        let (c, bytes) = claim();
        let key = "1".repeat(64);
        STOP.store(stage, Ordering::SeqCst);
        rt.observe(cut);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = rt.register_manifest(rt.revision(), &key, c.clone(), &bytes);
            }))
            .is_err()
        );
        drop(rt);
        let mut rt = f.open().unwrap();
        let prior = rt
            .register_manifest(rt.revision(), &key, c.clone(), &bytes)
            .unwrap();
        assert_eq!(prior["status"], "unknown_after_crash");
        assert_eq!(prior["operationId"], c.operation);
        assert_eq!(f.catalog.join("added").exists(), stage != 1);
        if stage != 1 {
            assert_eq!(
                fs::read(f.catalog.join("added/service.json")).unwrap(),
                bytes
            );
        }
    }
}
