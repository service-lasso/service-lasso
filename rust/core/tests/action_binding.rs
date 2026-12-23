use lasso_native::runtime::Runtime;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_lasso-native")).with_file_name(format!(
        "lasso-process-fixture{}",
        std::env::consts::EXE_SUFFIX
    ))
}
#[test]
fn command_admission_binds_real_native_bytes_inputs_and_current_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let services = dir.path().join("services");
    let folder = services.join("fixture");
    fs::create_dir_all(&folder).unwrap();
    let pin = format!("{:x}", Sha256::digest(fs::read(fixture()).unwrap()));
    let mut manifest = json!({"id":"fixture","name":"Fixture","executable":fixture(),"actions":{"capture":{"mode":"command","args":["capture"],"requiresConfirmation":true,"nativeSubcommandsSha256":pin,"payload":{"inline":true}}}});
    let file = folder.join("service.json");
    fs::write(&file, manifest.to_string()).unwrap();
    let custodian = fixture().with_file_name(format!(
        "lasso-process-custodian{}",
        std::env::consts::EXE_SUFFIX
    ));
    let mut rt = Runtime::open(&root, &services, &custodian).unwrap();
    let bind = |rt: &Runtime, params: &Value, confirmed| {
        rt.command_action_binding(
            "fixture",
            "capture",
            params,
            Some(&json!({"value":2})),
            None,
            confirmed,
        )
    };
    assert!(bind(&rt, &json!({}), false).is_err());
    let binding = bind(&rt, &json!({"value":1}), true).unwrap();
    assert_eq!(binding, bind(&rt, &json!({"value":1}), true).unwrap());
    assert_ne!(binding, bind(&rt, &json!({"value":3}), true).unwrap());
    manifest["actions"]["capture"]["nativeSubcommandsSha256"] = json!("0".repeat(64));
    fs::write(&file, manifest.to_string()).unwrap();
    assert!(
        bind(&rt, &json!({}), true).is_err(),
        "current declaration revocation must precede dispatch"
    );
    drop(rt);
    rt = Runtime::open(&root, &services, &custodian).unwrap();
    assert!(
        bind(&rt, &json!({}), true).is_err(),
        "reopen cannot approve changed executable pin"
    );
}
