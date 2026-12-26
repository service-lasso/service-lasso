//! Generated-input controller fixture only; not an HTTP handler or executor.
use anyhow::{Result, bail};
use lasso_api::{
    action_requests::{Request, Source},
    action_responses::{self, CommandStatus, Completed},
    wire,
};
use serde_json::{Value as V, json};
fn evaluate(value: V) -> Result<V> {
    let request = Request::parse(value["request"].as_str().unwrap_or("").as_bytes())?;
    if value["op"] == "parse" {
        return Ok(
            json!({"source":request.source,"workflowId":request.workflow_id,"scheduleId":request.schedule_id,
            "stepId":request.step_id,"parentActionId":request.parent_action_id,"params":request.params,
            "payload":request.payload,"payloadRef":request.payload_ref,"confirmed":request.confirmed}),
        );
    }
    let run = &value["run"];
    let string = |key: &str| -> Result<String> {
        Ok(run[key]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("command_state_unavailable"))?
            .into())
    };
    let status = match run["status"].as_str() {
        Some("succeeded") => CommandStatus::Succeeded,
        Some("failed") => CommandStatus::Failed,
        Some("timeout") => CommandStatus::Timeout,
        _ => bail!("command_state_unavailable"),
    };
    action_responses::command(
        &Completed {
            run_id: string("runId")?,
            service_id: string("serviceId")?,
            action_id: string("actionId")?,
            status,
            started_at: string("startedAt")?,
            finished_at: string("finishedAt")?,
            duration_ms: run["durationMs"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("command_state_unavailable"))?,
            exit_code: run["exitCode"].as_i64().map(i32::try_from).transpose()?,
            signal: run["signal"].as_str().map(str::to_owned),
        },
        &request,
        Some("fixture-owner"),
        Source::Manual,
    )
}
fn main() -> Result<()> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    while let Ok(raw) = wire::read_frame(&mut input, 131073) {
        let result = lasso_state::decode_bounded_json(&raw)
            .map_err(anyhow::Error::from)
            .and_then(evaluate);
        wire::write_frame(
            &mut output,
            &match result {
                Ok(value) => json!({"ok":true,"value":value}),
                Err(_) => json!({"ok":false,"error":"invalid_body"}),
            },
        )?;
    }
    Ok(())
}
