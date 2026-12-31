use lasso_api::{
    Query, Role,
    doctor::{self, Kind},
};
use serde_json::json;
fn query(role: Role) -> Query {
    Query {
        epoch: 1,
        revision: 7,
        request_id: "a".repeat(32),
        role,
        method: "POST".into(),
        target: "/api/operator/v2/services/svc/preview".into(),
        body: json!({"doctorRequest":{"kind":"preview","valid":true},"doctorSource":{"id":"svc","definitionRevision":"b".repeat(64),"generation":"7","modelEpoch":"1","available":true,"commitment":format!("doctor-{}","c".repeat(64))}}),
        services: vec![json!({"id":"svc"})],
        audit: vec![],
        digest: "b".repeat(64),
        binding: "private-credential-context".into(),
    }
}
#[test]
fn original_doctor_bodies_never_become_policy_worker_input() {
    let original = json!({"actionId":doctor::ACTION,"definitionRevision":"source","expectedRevision":"source","command":"PRIVATE","env":{"PASSWORD":"PRIVATE"}});
    assert!(doctor::select("POST", "/api/operator/v2/services/svc/preview", &original).is_some());
    let shape = doctor::shape(&original, Kind::Preview);
    assert_eq!(shape, json!({"kind":"preview","valid":false}));
    assert!(!shape.to_string().contains("PRIVATE"));
    for (method, path) in [
        ("POST", "/api/operator/v2/services/svc/preview?bad=true"),
        ("PUT", "/api/operator/v2/services/svc/preview"),
        ("POST", "/api/operator/v2/unknown"),
    ] {
        assert!(doctor::claimed(path, &original));
        let redacted = doctor::request_shape(method, path, &original);
        assert_eq!(redacted, json!({"kind":"invalid","valid":false}));
        assert!(!redacted.to_string().contains("PRIVATE"));
    }
    let valid = json!({"actionId":doctor::ACTION,"definitionRevision":"source","expectedRevision":"source"});
    assert!(doctor::valid_body(&valid, Kind::Preview));
    let execute = json!({"planId":format!("doctor-plan-{}","a".repeat(32)),"expectedRevision":"source","idempotencyKey":"PRIVATE","confirmationId":"PRIVATE","confirmationResponse":"PRIVATE"});
    assert_eq!(
        doctor::shape(&execute, Kind::Execute),
        json!({"kind":"execute","valid":true})
    );
    let mut extra = execute;
    extra["input"] = json!({});
    assert!(!doctor::valid_body(&extra, Kind::Execute));
}
#[test]
fn doctor_policy_denies_roles_bad_source_and_unsupported_preflight() {
    for (role, status) in [
        (Role::Anonymous, 401),
        (Role::Observer, 403),
        (Role::Lifecycle, 403),
        (Role::Admin, 200),
    ] {
        let decision = doctor::decide(&query(role)).unwrap();
        assert_eq!(decision.status, status);
        assert!(decision.effect.is_none());
    }
    let mut q = query(Role::Admin);
    q.body["doctorSource"]["generation"] = json!("6");
    assert_eq!(doctor::decide(&q).unwrap().status, 503);
    let mut q = query(Role::Admin);
    q.body["doctorSource"]["available"] = json!(false);
    assert_eq!(doctor::decide(&q).unwrap().status, 422);
}
#[test]
fn doctor_operation_routes_use_one_closed_namespace() {
    assert!(doctor::valid_body(&serde_json::Value::Null, Kind::Read));
    assert!(!doctor::valid_body(&json!({"force":true}), Kind::Read));
    let path = format!(
        "/api/operator/v2/operations/doctor-operation-{}",
        "a".repeat(32)
    );
    assert!(doctor::endpoint("GET", &path).is_some());
    for suffix in ["/read", "?unknown=true", "/cancel/extra"] {
        assert!(doctor::endpoint("GET", &(path.clone() + suffix)).is_none());
    }
    assert!(doctor::endpoint("POST", &(path + "/cancel")).is_some());
    assert!(doctor::valid_body(&json!({}), Kind::Cancel));
    assert!(!doctor::valid_body(&json!({"force":true}), Kind::Cancel));
}
