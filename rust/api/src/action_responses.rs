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

use crate::action_requests::{Request, Source};
use anyhow::{Result, ensure};
use chrono::{DateTime, SecondsFormat};

/// An observed terminal outcome, never an accepted or pending invocation.
#[derive(Clone, Copy)]
pub enum CommandStatus {
    Succeeded,
    Failed,
    Timeout,
}
/// Intentionally neither Debug nor Serialize. No command or output field exists.
pub struct Completed {
    pub run_id: String,
    pub service_id: String,
    pub action_id: String,
    pub status: CommandStatus,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: u64,
    pub exit_code: Option<i32>,
    pub signal: Option<String>,
}
fn identifier(value: &str) -> bool {
    (1..=200).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._:-".contains(&b))
}
fn metadata(value: Option<&str>) -> Option<&str> {
    value.filter(|s| identifier(s))
}
/// Trusted source describes authenticated orchestration, not Request.source.
/// HTTP integrations must pass Manual unless a separate workflow owner is verified.
pub fn command(
    run: &Completed,
    request: &Request,
    trusted_actor: Option<&str>,
    trusted_source: Source,
) -> Result<Value> {
    ensure!(
        identifier(&run.run_id)
            && lasso_native::manifest::part(&run.service_id).is_ok()
            && lasso_native::manifest::part(&run.action_id).is_ok()
            && run.duration_ms <= u32::MAX as u64,
        "command_state_unavailable"
    );
    let start = DateTime::parse_from_rfc3339(&run.started_at)
        .map_err(|_| anyhow::anyhow!("command_state_unavailable"))?;
    let finish = DateTime::parse_from_rfc3339(&run.finished_at)
        .map_err(|_| anyhow::anyhow!("command_state_unavailable"))?;
    ensure!(finish >= start, "command_state_unavailable");
    ensure!(
        run.signal.as_deref().is_none_or(|s| matches!(
            s,
            "SIGABRT"
                | "SIGALRM"
                | "SIGBUS"
                | "SIGCHLD"
                | "SIGCONT"
                | "SIGFPE"
                | "SIGHUP"
                | "SIGILL"
                | "SIGINT"
                | "SIGKILL"
                | "SIGPIPE"
                | "SIGQUIT"
                | "SIGSEGV"
                | "SIGSTOP"
                | "SIGTERM"
                | "SIGTRAP"
                | "SIGTSTP"
                | "SIGTTIN"
                | "SIGTTOU"
                | "SIGUSR1"
                | "SIGUSR2"
                | "SIGXCPU"
                | "SIGXFSZ"
        )),
        "command_state_unavailable"
    );
    ensure!(
        run.exit_code.is_none() || run.signal.is_none(),
        "command_state_unavailable"
    );
    let (status, ok, message) = match run.status {
        CommandStatus::Succeeded => {
            ensure!(
                run.exit_code == Some(0) && run.signal.is_none(),
                "command_state_unavailable"
            );
            (
                "succeeded",
                true,
                format!("Action \"{}\" completed.", run.action_id),
            )
        }
        CommandStatus::Failed => {
            ensure!(run.exit_code != Some(0), "command_state_unavailable");
            (
                "failed",
                false,
                format!(
                    "Action \"{}\" failed with exit code {}.",
                    run.action_id,
                    run.exit_code
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "unknown".into())
                ),
            )
        }
        CommandStatus::Timeout => (
            "timeout",
            false,
            format!("Action \"{}\" timed out.", run.action_id),
        ),
    };
    let payload_source = match (request.payload.is_some(), request.payload_ref.is_some()) {
        (false, false) => "none",
        (true, false) => "inline",
        (false, true) => "reference",
        (true, true) => "mixed",
    };
    Ok(
        json!({"ok":ok,"serviceId":run.service_id,"actionId":run.action_id,"message":message,"run":{
            "runId":run.run_id,"serviceId":run.service_id,"actionId":run.action_id,"status":status,
            "startedAt":start.to_rfc3339_opts(SecondsFormat::Millis,true),"finishedAt":finish.to_rfc3339_opts(SecondsFormat::Millis,true),
            "durationMs":run.duration_ms,"exitCode":run.exit_code,"signal":run.signal,"message":message,
            "command":"[redacted]","logs":{"logPath":null,"stdoutPath":null,"stderrPath":null},
            "metadata":{"source":trusted_source,"actor":metadata(trusted_actor),"workflowId":metadata(request.workflow_id.as_deref()),
                "scheduleId":metadata(request.schedule_id.as_deref()),"stepId":metadata(request.step_id.as_deref()),
                "parentActionId":metadata(request.parent_action_id.as_deref()),"params":{},
                "payload":{"source":payload_source,"referenceId":null,"inline":{}}}
        }}),
    )
}
