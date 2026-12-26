use lasso_api::action_responses;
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

fn completed() -> lasso_api::action_responses::Completed {
    use lasso_api::action_responses::{CommandStatus, Completed};
    Completed {
        run_id: "run-fixture".into(),
        service_id: "fixture".into(),
        action_id: "capture".into(),
        status: CommandStatus::Succeeded,
        started_at: "2026-12-26T00:00:00.000Z".into(),
        finished_at: "2026-12-26T00:00:00.010Z".into(),
        duration_ms: 10,
        exit_code: Some(0),
        signal: None,
    }
}
#[test]
fn terminal_projection_never_serializes_parameters_command_bodies_or_caller_authority() {
    use lasso_api::{
        action_requests::{Request, Source},
        action_responses::command,
    };
    let request=Request::parse(br#"{"source":"scheduler","actor":"PRIVATE_ACTOR","params":{"secret":"PRIVATE_PARAM"},"payload":{"secret":"PRIVATE_PAYLOAD"},"payloadRef":"PRIVATE_REFERENCE","workflowId":"fixture"}"#).unwrap();
    let value = command(&completed(), &request, Some("local-admin"), Source::Manual).unwrap();
    assert_eq!(value["run"]["metadata"]["source"], "manual");
    assert_eq!(value["run"]["metadata"]["actor"], "local-admin");
    assert_eq!(value["run"]["metadata"]["payload"]["source"], "mixed");
    assert_eq!(value["run"]["command"], "[redacted]");
    assert!(!value.to_string().contains("PRIVATE_"));
}
#[test]
fn incoherent_terminal_outcomes_and_private_signal_or_identity_fail_closed() {
    use lasso_api::{
        action_requests::{Request, Source},
        action_responses::{CommandStatus, command},
    };
    let request = Request::parse(b"{}").unwrap();
    let project =
        |run: &lasso_api::action_responses::Completed| command(run, &request, None, Source::Manual);
    let mut run = completed();
    run.exit_code = Some(7);
    assert!(project(&run).is_err());
    run.status = CommandStatus::Failed;
    assert_eq!(project(&run).unwrap()["run"]["status"], "failed");
    run.signal = Some("SIGKILL".into());
    assert!(project(&run).is_err());
    run.status = CommandStatus::Timeout;
    assert!(project(&run).is_err());
    run.exit_code = None;
    run.signal = Some("SIGKILL".into());
    assert_eq!(project(&run).unwrap()["run"]["status"], "timeout");
    run.signal = Some("PRIVATE_SIGNAL".into());
    assert!(project(&run).is_err());
    run.signal = None;
    run.run_id = "/private/path".into();
    assert!(project(&run).is_err());
    run = completed();
    run.finished_at = "invalid".into();
    assert!(project(&run).is_err());
    run = completed();
    run.finished_at = "2025-12-26T00:00:00Z".into();
    assert!(project(&run).is_err());
}
