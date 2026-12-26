//! Offline verified archives with generated child programs. No host runtime lookup.
use lasso_catalog::{Host, Receipt, resolve};
use lasso_native::runtime::Runtime;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn digest(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}
fn call(rt: &mut Runtime, action: &str, id: &str) -> anyhow::Result<Value> {
    rt.dispatch(serde_json::from_value(
        json!({"serviceId":id,"action":action,"generation":rt.revision(),"offline":true}),
    )?)
}
fn write(folder: &Path, manifest: &Value) {
    let dir = folder.join(manifest["id"].as_str().unwrap());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("service.json"), manifest.to_string()).unwrap();
}
#[test]
fn actual_catalog_aliases_are_selected_only_from_verified_payloads() {
    for (id, key) in [("@java", "JAVA"), ("@node", "NODE"), ("@python", "PYTHON")] {
        let temp = tempfile::tempdir().unwrap();
        let services = temp.path().join("services");
        let workspace = temp.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let declared: Value = serde_json::from_slice(
            &fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../services")
                    .join(id)
                    .join("service.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let program = Path::new(env!("CARGO_BIN_EXE_lasso-native"))
            .with_file_name(format!("lasso-process-fixture{}", env::consts::EXE_SUFFIX));
        let name = if cfg!(windows) {
            "fixture.exe"
        } else {
            "fixture"
        };
        let bytes = fs::read(&program).unwrap();
        let hash = digest(&bytes);
        let provider = json!({"id":id,"name":"Provider","role":"provider","version":"1","globalenv":declared["globalenv"],"env":{"MARKER":"provider"},
            "artifact":{"kind":"archive","source":{"type":"github-release","repo":"example/runtime","tag":"v1"},"platforms":{"default":{"command":name,"archiveType":"zip","assetName":"fixture.zip","sha256":hash}}}});
        write(&services, &provider);
        write(
            &services,
            &json!({"id":"consumer","name":"Consumer","depend_on":[id],"execservice":id,
            "args":["provider-alias",key],"env":{"MARKER":"consumer","ALIAS_COMMAND":format!("${{{key}}}"),"ALIAS_ROOT":format!("${{{key}_HOME}}")}}),
        );
        let custodian = Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
            "lasso-process-custodian{}",
            env::consts::EXE_SUFFIX
        ));
        let open = || Runtime::open(&workspace, &services, &custodian).unwrap();
        let mut rt = open();
        assert!(call(&mut rt, "configure", id).is_err());
        let selection = resolve(&provider, &Host::current()).unwrap();
        let base = rt
            .physical_root()
            .join(".service-lasso/native-state/services");
        let entry = base
            .join("artifacts")
            .join(digest(&serde_json::to_vec(&selection).unwrap()));
        let root = entry.join("payload");
        fs::create_dir_all(&root).unwrap();
        let command = root.join(name);
        fs::copy(&program, &command).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let receipt = Receipt {
            selection,
            sha256: hash.clone(),
            size: bytes.len() as u64,
            root,
            command: command.clone(),
            args: vec![],
            reused: false,
            files: [(name.to_owned(), hash)].into(),
        };
        fs::write(
            entry.join("receipt.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        call(&mut rt, "install", id).unwrap();
        call(&mut rt, "configure", id).unwrap();
        let ready = base
            .join("run/consumer")
            .join(&rt.inventory.digest)
            .join("ready");
        for _ in 0..2 {
            call(&mut rt, "start", "consumer").unwrap();
            let deadline = Instant::now() + Duration::from_secs(6);
            while !ready.exists() {
                assert!(Instant::now() < deadline && rt.running("consumer"));
                thread::sleep(Duration::from_millis(15));
            }
            assert!(!rt.running(id));
            call(&mut rt, "stop", "consumer").unwrap();
            fs::remove_file(&ready).unwrap();
            drop(rt);
            rt = open();
        }
        fs::write(&command, b"modified").unwrap();
        assert!(call(&mut rt, "start", "consumer").is_err());
        assert!(!rt.running("consumer"));
    }
}
