use lasso_workflows::{execute, plan_action};
use serde_json::{Value, json};
fn service(actions: Value) -> Value {
    json!({"manifest":{"id":"fixture","actions":actions}})
}
fn code(s: &Value, id: &str, p: Value) -> String {
    plan_action(s, id, &p).unwrap_err().code
}
#[test]
fn plans_never_authorize_execution_and_validate_nested_parameters() {
    let s = service(
        json!({"root":{"mode":"workflow","steps":[{"id":"one","actionId":"leaf","parameters":{"n":1},"run":"always"}]},"leaf":{"mode":"command","command":"DO NOT EXECUTE","payload":{"schema":{"type":"object","required":["n"],"properties":{"n":{"type":"integer"}},"additionalProperties":false}}}}),
    );
    let p = plan_action(&s, "root", &json!({})).unwrap();
    assert!(!p.executable);
    assert!(!p.steps[0].action.executable);
    assert_eq!(p.steps[0].action.parameters, json!({"n":1}));
    assert_eq!(execute(&p).unwrap_err().code, "unsupported_action");
    for value in [
        json!({}),
        json!({"n":1.2}),
        json!({"n":"1"}),
        json!({"n":1,"extra":0}),
    ] {
        assert_eq!(code(&s, "leaf", value), "invalid_action_payload");
    }
}
#[test]
fn rejects_cycles_unknown_references_and_duplicate_ids() {
    assert_eq!(
        code(
            &service(
                json!({"a":{"steps":[{"id":"x","actionId":"b"}]},"b":{"steps":[{"id":"y","actionId":"a"}]}})
            ),
            "a",
            json!({})
        ),
        "workflow_cycle"
    );
    assert_eq!(
        code(
            &service(json!({"a":{"steps":[{"id":"x","actionId":"missing"}]}})),
            "a",
            json!({})
        ),
        "unknown_action"
    );
    assert_eq!(
        code(
            &service(
                json!({"a":{"steps":[{"id":"x","actionId":"leaf"},{"id":"x","actionId":"leaf"}]},"leaf":{}})
            ),
            "a",
            json!({})
        ),
        "invalid_workflow"
    );
}
#[test]
fn rejects_conditions_bad_types_and_disabled_services() {
    for (field, value, expected) in [
        ("condition", json!("true"), "unsupported_condition"),
        ("type", json!("shell"), "unsupported_action"),
        ("run", json!("sometimes"), "invalid_workflow"),
        ("run", Value::Null, "invalid_workflow"),
        ("parameters", json!([]), "invalid_workflow"),
    ] {
        let mut step = json!({"id":"x","actionId":"leaf"});
        step[field] = value;
        assert_eq!(
            code(
                &service(json!({"a":{"steps":[step]},"leaf":{}})),
                "a",
                json!({})
            ),
            expected
        );
    }
    let mut s = service(json!({"a":{}}));
    s["manifest"]["enabled"] = json!(false);
    assert_eq!(code(&s, "a", json!({})), "disabled_service");
}
#[test]
fn bounds_graph_depth_expansion_and_payload_bytes() {
    let mut actions = serde_json::Map::new();
    for i in 0..35 {
        actions.insert(
            format!("a{i}"),
            json!({"steps":[{"id":"x","actionId":format!("a{}",i+1)}]}),
        );
    }
    actions.insert("a35".into(), json!({}));
    assert_eq!(
        code(&service(Value::Object(actions)), "a0", json!({})),
        "workflow_limit"
    );
    let steps: Vec<_> = (0..256)
        .map(|i| json!({"id":i.to_string(),"actionId":"leaf"}))
        .collect();
    assert_eq!(
        code(
            &service(json!({"a":{"steps":steps},"leaf":{}})),
            "a",
            json!({})
        ),
        "workflow_limit"
    );
    assert_eq!(
        code(
            &service(json!({"a":{}})),
            "a",
            json!({"large":"x".repeat(65536)})
        ),
        "workflow_limit"
    );
}
