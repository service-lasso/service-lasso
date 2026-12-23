#[path = "../src/action_responses.rs"]
mod action_responses;
use lasso_workflows::automation::{Run, Status};
use serde_json::json;
fn run() -> Run {
    serde_json::from_value(json!({"id":"run-fixture","key":"PRIVATE_FIXTURE_KEY","service":{"manifest":{"id":"fixture"},"sourcePath":"PRIVATE_FIXTURE_PATH","ownerBinding":"PRIVATE_FIXTURE_OWNER"},"action_id":"capture","parameters":{"secret":"PRIVATE_FIXTURE_PARAMS"},"due_at_ms":1000,"schedule":"Once","status":"pending","tasks":[{"action_id":"capture","parameters":{"secret":"PRIVATE_FIXTURE_TASK"},"requires":[],"status":"pending","error":null}],"error":null,"schedule_error":null,"fingerprint":"PRIVATE_FIXTURE_FINGERPRINT","origin":"PRIVATE_FIXTURE_ORIGIN"})).unwrap()
}
#[test]
fn projection_is_explicitly_versioned_and_drops_private_ledger_material() {
    let mut run = run();
    run.error = Some("PRIVATE_FIXTURE_ERROR /private/path".into());
    run.tasks[0].error = Some("PRIVATE_FIXTURE_TASK_ERROR".into());
    run.schedule_error = Some("PRIVATE_FIXTURE_SCHEDULE_ERROR".into());
    let view = action_responses::workflow(&run);
    assert_eq!(view["contractVersion"], "native-workflow-v1");
    assert_eq!(view["serviceId"], "fixture");
    assert_eq!(view["error"], "workflow_failed");
    assert_eq!(view["scheduleError"], "schedule_failed");
    assert!(!view.to_string().contains("PRIVATE_FIXTURE"));
    for field in ["key", "parameters", "fingerprint", "origin", "service"] {
        assert!(view.get(field).is_none());
    }
}
#[test]
fn uncertain_effect_remains_distinct_from_success_and_other_terminal_states() {
    let mut run = run();
    for (state, expected) in [
        (Status::Pending, "pending"),
        (Status::Running, "running"),
        (Status::Succeeded, "succeeded"),
        (Status::Failed, "failed"),
        (Status::Cancelled, "cancelled"),
        (Status::Skipped, "skipped"),
    ] {
        run.status = state;
        assert_eq!(action_responses::workflow(&run)["status"], expected);
    }
    run.status = Status::Failed;
    run.error = Some("interrupted_effect".into());
    run.tasks[0].status = Status::Failed;
    run.tasks[0].error = Some("interrupted_effect".into());
    let view = action_responses::workflow(&run);
    assert_eq!(view["status"], "uncertain");
    assert_eq!(view["tasks"][0]["status"], "uncertain");
    assert_eq!(view["error"], "interrupted_effect");
}

#[test]
fn malformed_identity_cannot_expand_projection_into_a_private_object() {
    let mut run = run();
    run.service["manifest"]["id"] = json!({"private":"PRIVATE_FIXTURE"});
    let view = action_responses::workflow(&run);
    assert!(view["serviceId"].is_null());
    assert!(!view.to_string().contains("PRIVATE_FIXTURE"));
}
