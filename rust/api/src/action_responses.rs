//! Closed workflow v1 projection. Private ledger data is never serialized whole.
use lasso_workflows::automation::{Run, Status};
use serde_json::{Value, json};

fn status(status: &Status, error: Option<&str>) -> &'static str {
    if *status == Status::Failed && error == Some("interrupted_effect") {
        return "uncertain";
    }
    match status {
        Status::Pending => "pending",
        Status::Running => "running",
        Status::Succeeded => "succeeded",
        Status::Failed => "failed",
        Status::Cancelled => "cancelled",
        Status::Skipped => "skipped",
    }
}
/// Only safe fixed error categories cross the API; raw executor messages and
/// persisted source documents may contain private input or host locations.
fn error(error: Option<&str>) -> Option<&'static str> {
    error.map(|e| match e {
        "interrupted_effect" => "interrupted_effect",
        _ => "workflow_failed",
    })
}
pub fn workflow(run: &Run) -> Value {
    json!({
        "contractVersion":"native-workflow-v1",
        "runId":run.id,
        "serviceId":run.service["manifest"]["id"].as_str(),
        "actionId":run.action_id,
        "status":status(&run.status,run.error.as_deref()),
        "dueAtMs":run.due_at_ms,
        "error":error(run.error.as_deref()),
        "scheduleError":run.schedule_error.as_ref().map(|_|"schedule_failed"),
        "tasks":run.tasks.iter().map(|task|json!({"actionId":task.action_id,"status":status(&task.status,task.error.as_deref()),"error":error(task.error.as_deref())})).collect::<Vec<_>>()
    })
}
