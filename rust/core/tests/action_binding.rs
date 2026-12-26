use lasso_native::runtime::{CommandInput, CommandOrigin, Runtime};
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
            CommandInput {
                params,
                inline: Some(&json!({"value":2})),
                reference_id: None,
                confirmed,
                origin: CommandOrigin::Manual,
            },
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
#[test]
fn reference_policy_denial_precedes_missing_path_and_manual_only_origin() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let services = dir.path().join("services");
    let folder = services.join("fixture");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("service.json");
    let mut m = json!({"id":"fixture","name":"Fixture","executable":fixture(),"actions":{"capture":{"mode":"command","manualOnly":true,"payload":{"inline":true}}}});
    let custodian = fixture().with_file_name(format!(
        "lasso-process-custodian{}",
        std::env::consts::EXE_SUFFIX
    ));
    let params = json!({});
    for policy in [
        json!({"inline":true}),
        json!({"references":true}),
        json!({"inline":true,"references":true}),
    ] {
        m["actions"]["capture"]["payload"] = policy;
        fs::write(&file, m.to_string()).unwrap();
        let rt = Runtime::open(&root, &services, &custodian).unwrap();
        let expected = if m["actions"]["capture"]["payload"]["inline"] != true {
            "inline_action_payload_not_allowed"
        } else if m["actions"]["capture"]["payload"]["references"] != true {
            "referenced_action_payload_not_allowed"
        } else {
            "mixed_action_payload_not_allowed"
        };
        let cwd = root
            .join(".service-lasso/native-state/services/run/fixture")
            .join(&rt.inventory.digest);
        fs::create_dir_all(cwd.join(".state/action-payloads")).unwrap();
        fs::create_dir_all(cwd.join("data")).unwrap();
        fs::write(cwd.join(".state/action-payloads/existing.json"), "{}").unwrap();
        for id in ["missing", "existing"] {
            let error = rt
                .command_action_binding(
                    "fixture",
                    "capture",
                    CommandInput {
                        params: &params,
                        inline: Some(&params),
                        reference_id: Some(id),
                        confirmed: true,
                        origin: CommandOrigin::Manual,
                    },
                )
                .err()
                .unwrap();
            assert_eq!(error.to_string(), expected);
        }
        let error = rt
            .command_action_binding(
                "fixture",
                "capture",
                CommandInput {
                    params: &params,
                    inline: None,
                    reference_id: None,
                    confirmed: true,
                    origin: CommandOrigin::Schedule,
                },
            )
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "manual_only_action");
    }
}
#[test]
fn command_input_expansion_and_unbound_capabilities_remain_denied() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let services = dir.path().join("services");
    let folder = services.join("fixture");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("service.json");
    let pin = format!("{:x}", Sha256::digest(fs::read(fixture()).unwrap()));
    let baseline = json!({"mode":"command","args":["capture"],"nativeSubcommandsSha256":pin});
    let custodian = fixture().with_file_name(format!(
        "lasso-process-custodian{}",
        std::env::consts::EXE_SUFFIX
    ));
    for (key, value) in [
        ("mode", json!("handler")),
        ("command", json!("node")),
        ("commandline", json!({"default":"fixture capture"})),
        ("args", json!(["${CLIENT_VALUE}"])),
        ("args", json!(["../input"])),
        ("args", json!(["--eval"])),
        ("cwd", json!("/")),
        ("env", json!({"PATH":"foreign"})),
        ("env", json!({"VALUE":"${BROKER_SECRET}"})),
        ("permissions", json!(["materialize"])),
        ("timeoutSeconds", json!(0)),
        ("timeoutSeconds", json!(301)),
    ] {
        let mut action = baseline.clone();
        action[key] = value;
        let manifest = json!({"id":"fixture","name":"Fixture","executable":fixture(),"actions":{"capture":action}});
        fs::write(&file, manifest.to_string()).unwrap();
        let rt = Runtime::open(&root, &services, &custodian).unwrap();
        assert!(
            rt.command_action_binding(
                "fixture",
                "capture",
                CommandInput {
                    params: &json!({}),
                    inline: None,
                    reference_id: None,
                    confirmed: true,
                    origin: CommandOrigin::Manual
                }
            )
            .is_err(),
            "accepted unsupported {key}"
        );
    }
}

#[test]
fn direct_platform_action_stays_bound_to_installed_service_and_native_policy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    drop(lasso_state::create_private_workspace(&root).unwrap());
    let services = dir.path().join("services");
    let folder = services.join("fixture");
    fs::create_dir_all(&folder).unwrap();
    let program = fixture();
    let pin = format!("{:x}", Sha256::digest(fs::read(&program).unwrap()));
    let host = lasso_native::manifest::host().0;
    let selected = format!("{} capture", serde_json::to_string(&program).unwrap());
    let mut cases = json!({
        "host":{"mode":"handler","commandline":{(host):selected,"default":"other exit"},"args":["--bad"]},
        "fallback":{"mode":"command","commandline":{"default":selected}},
        "disabled":{"mode":"handler","commandline":{(host):"","default":selected}},
        "naked":{"mode":"handler"},
        "other":{"mode":"handler","commandline":{"default":"other capture"}},
        "dynamic":{"mode":"command","commandline":{"default":format!("{selected} ${{INPUT}}")}},
        "bad":{"mode":"command","commandline":{"default":format!("{selected} --bad")}},
        "broken":{"mode":"command","commandline":{"default":format!("{selected} 'broken")}},
        "builtin":{"mode":"built-in","commandline":{"default":selected}},
        "workflow":{"mode":"workflow","commandline":{"default":selected}}
    });
    for action in cases.as_object_mut().unwrap().values_mut() {
        action["nativeSubcommandsSha256"] = json!(pin);
    }
    fs::write(
        folder.join("service.json"),
        json!({"id":"fixture","name":"Fixture","executable":program,"actions":cases}).to_string(),
    )
    .unwrap();
    let custodian = fixture().with_file_name(format!(
        "lasso-process-custodian{}",
        std::env::consts::EXE_SUFFIX
    ));
    let rt = Runtime::open(&root, &services, &custodian).unwrap();
    for name in cases.as_object().unwrap().keys() {
        let input = CommandInput {
            params: &json!({}),
            inline: None,
            reference_id: None,
            confirmed: true,
            origin: CommandOrigin::Manual,
        };
        assert_eq!(
            rt.command_action_binding("fixture", name, input).is_ok(),
            matches!(name.as_str(), "host" | "fallback"),
            "{name}"
        );
    }
}
