use lasso_api::{Role, fleet};
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[test]
fn runtime_shape_retains_order_authority_and_null_denied_grants() {
    let mut plans = serde_json::Map::new();
    for action in fleet::ACTIONS {
        plans.insert(
            action.into(),
            json!({"availability":fleet::available(),"targets":["private-native-target"]}),
        );
    }
    let source = json!({"runtimeRevision":format!("runtime-{}","a".repeat(64)),"generation":"7","modelEpoch":"1","startup":{"autostart":false},"plans":plans});
    let old = fleet::runtime_availability(&source, false, Role::Admin).unwrap();
    assert_eq!(old["capabilities"].as_array().unwrap().len(), 2);
    assert!(old.get("startup").is_none());
    let extended = fleet::runtime_availability(&source, true, Role::Admin).unwrap();
    assert_eq!(extended["startup"]["autostart"], false);
    assert_eq!(
        extended["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        fleet::ACTIONS
    );
    let denied = fleet::runtime_availability(&source, true, Role::Observer).unwrap();
    assert!(
        denied["mutationBindings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["expectedRevision"].is_null()
                && b["availability"]["reasonCode"] == "permission_denied")
    );
    assert!(!denied.to_string().contains("private-native-target"));
}
#[test]
fn runtime_body_is_exact_and_keeps_autostart_out_of_execute() {
    for action in fleet::ACTIONS {
        let mut body = json!({"actionId":action,"expectedRevision":"issued"});
        if action == "runtime_set_autostart" {
            body["autostart"] = json!(false);
        }
        assert_eq!(fleet::body(&body, false).unwrap(), action);
        body["callerPlan"] = json!("not-authority");
        assert!(fleet::body(&body, false).is_err());
    }
    let mut execute = json!({"actionId":"runtime_set_autostart","expectedRevision":"issued","planId":"issued-plan","idempotencyKey":"private-key","confirmationId":"issued-confirmation","confirmationResponse":"issued phrase"});
    assert!(fleet::body(&execute, true).is_ok());
    let shape = fleet::request_shape(&execute, true);
    assert_eq!(
        shape,
        json!({"valid":true,"actionId":"runtime_set_autostart"})
    );
    assert!(!shape.to_string().contains("private-key"));
    execute["autostart"] = json!(true);
    assert!(fleet::body(&execute, true).is_err());
}
#[test]
fn recovery_projection_does_not_copy_private_material_and_rejects_bad_counts() {
    let mut source = json!([{"kind":"restart","at":"2026-12-26T00:00:00Z","ok":false,"command":"PRIVATE","stdout":"PRIVATE","path":"/PRIVATE"},{"kind":"monitor","at":"2026-12-26T00:00:01Z","reason":"PRIVATE"},{"kind":"doctor","at":"2026-12-26T00:00:02Z","ok":true,"blocked":false,"stepSummary":{"total":3,"failed":0}}]);
    let (rows, truncated) = fleet::recovery_rows(&source).unwrap();
    assert!(!truncated);
    assert_eq!(rows[0]["status"], "failed");
    assert_eq!(rows[1]["status"], "observed");
    assert_eq!(rows[2]["stepCount"], 3);
    assert!(!serde_json::to_string(&rows).unwrap().contains("PRIVATE"));
    source[2]["stepSummary"]["failed"] = json!(4);
    assert!(fleet::recovery_rows(&source).is_err());
    source[2]["stepSummary"]["failed"] = Value::Null;
    assert!(fleet::recovery_rows(&source).is_err());
}
#[test]
fn recovery_cursor_binds_actor_and_frozen_rows() {
    let mut pages = fleet::Pages::default();
    let rows = (0..30).map(|n| json!({"n":n})).collect::<Vec<_>>();
    let first = pages
        .page(rows, false, "actor-and-service", &BTreeMap::new())
        .unwrap();
    assert_eq!(first["rows"].as_array().unwrap().len(), 25);
    let args = BTreeMap::from([(
        "cursor".into(),
        first["nextCursor"].as_str().unwrap().into(),
    )]);
    assert_eq!(
        pages
            .page(vec![], false, "another-actor", &args)
            .unwrap_err(),
        "binding_stale"
    );
    let next = pages
        .page(vec![], false, "actor-and-service", &args)
        .unwrap();
    assert_eq!(next["rows"].as_array().unwrap().len(), 5);
    assert!(next["nextCursor"].is_null());
    assert_eq!(first["sourceRevision"], next["sourceRevision"]);
}

#[test]
fn reload_public_target_order_is_shutdown_order_without_rewriting_native_plan() {
    let native = json!({"actionId":"runtime_reload","targets":["db","api"],"planId":"owned-plan","generation":"1","modelEpoch":"1","confirmation":{},"expiresAt":"2026-12-26T00:00:00Z"});
    let public = fleet::preview(&native, "issued", "runtime_reload", false);
    assert_eq!(public["targets"], json!(["api", "db"]));
    assert_eq!(native["targets"], json!(["db", "api"]));
}
