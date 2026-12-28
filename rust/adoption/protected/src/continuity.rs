//! Generated prior-writer closure only. No record can authorize a dispatch.
use super::*;
use anyhow::Context;
const SERVICE: &str = "protected-demo";
#[derive(Default)]
pub(super) struct Records {
    pub(super) operations: Value,
    pub(super) confirmations: Value,
    pub(super) history: Value,
    pub(super) runs: Value,
}
fn one(rows: &Value) -> Result<&Value> {
    let [row] = rows.as_array().context("history required")?.as_slice() else {
        bail!("unexpected history count")
    };
    Ok(row)
}
fn instant(value: &Value) -> Result<i64> {
    let text = value.as_str().context("timestamp required")?;
    let time = chrono::DateTime::parse_from_rfc3339(text)?;
    ensure!(
        text.len() == 24
            && time.timestamp_subsec_nanos() < 1_000_000_000
            && time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true) == text,
        "invalid history timestamp"
    );
    Ok(time.timestamp_millis())
}
fn named(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.len() <= 256)
}
impl Records {
    pub(super) fn verify(&self, (runtime, service): (Vec<Value>, Vec<Value>)) -> Result<()> {
        let recovery = one(&self.history["events"])?;
        ensure!(
            self.history["serviceId"] == SERVICE
                && recovery["serviceId"] == SERVICE
                && recovery["kind"] == "restart"
                && recovery["ok"] == false
                && recovery["message"] == "Generated interrupted handover observation"
                && instant(&self.history["updatedAt"])? >= instant(&recovery["at"])?,
            "inconsistent recovery"
        );
        let run = one(&self.runs)?;
        let [event] = service.as_slice() else {
            bail!("service event count")
        };
        ensure!(
            run["serviceId"] == SERVICE
                && named(&run["runId"])
                && run["actionId"] == "append-once"
                && run["status"] == "succeeded"
                && run["exitCode"] == 0
                && run.get("signal") == Some(&Value::Null)
                && run["durationMs"].is_u64()
                && instant(&run["finishedAt"])? >= instant(&run["startedAt"])?
                && event["serviceId"] == SERVICE
                && event["action"] == "service.action.run"
                && event["outcome"] == "success"
                && event["metadata"]["runId"] == run["runId"]
                && event["metadata"]["runStatus"] == run["status"],
            "inconsistent service history"
        );
        let rows = self.operations.as_array().context("missing operations")?;
        ensure!(rows.len() == 2, "operation count");
        let find = |status: &str| {
            rows.iter()
                .find(|r| r["status"] == status)
                .context("missing claim")
        };
        let done = find("succeeded")?;
        let active = find("running")?;
        let consent = one(&self.confirmations)?;
        ensure!(
            consent["status"] == "completed"
                && consent["action"] == "declared_action_run"
                && consent["action"] == done["action"]
                && consent["parameters"]["stepId"] == run["actionId"]
                && consent["parameters"]["serviceId"] == SERVICE
                && consent["targets"] == json!([SERVICE])
                && consent["actorId"] == done["actorId"]
                && consent["clientId"] == done["clientId"]
                && active["action"] == "service_restart"
                && done["operationId"] != active["operationId"]
                && done["correlationId"] != active["correlationId"],
            "inconsistent confirmation"
        );
        let [
            denied,
            accepted,
            preview,
            start,
            action,
            success,
            end,
            interrupted,
        ] = runtime.as_slice()
        else {
            bail!("unexpected runtime history")
        };
        ensure!(
            denied["action"] == "auth.local.denied"
                && denied["outcome"] == "failure"
                && accepted["action"] == "auth.local.accepted"
                && accepted["outcome"] == "success",
            "missing prior auth history"
        );
        for (event, kind, claim) in [
            (preview, "mcp.action.preflight", consent),
            (start, "mcp.operation.started", done),
            (action, "mcp.action.started", done),
            (success, "mcp.action.succeeded", done),
            (end, "mcp.operation.succeeded", done),
            (interrupted, "mcp.operation.started", active),
        ] {
            let meta = &event["metadata"];
            ensure!(
                event["action"] == kind
                    && event["outcome"] == "success"
                    && named(&claim["actorId"])
                    && named(&claim["clientId"])
                    && named(&claim["correlationId"])
                    && event["actor"] == claim["actorId"]
                    && event["correlationId"] == claim["correlationId"]
                    && meta["clientId"] == claim["clientId"]
                    && meta["action"] == claim["action"]
                    && meta["targetIds"] == json!([SERVICE]),
                "unbound runtime event"
            );
            if kind.starts_with("mcp.operation.") {
                ensure!(
                    named(&claim["operationId"])
                        && meta["operationId"] == claim["operationId"]
                        && claim["targetIds"] == meta["targetIds"]
                        && claim["cancellationSupported"].is_boolean()
                        && meta["cancellationSupported"] == claim["cancellationSupported"],
                    "unbound operation"
                );
            }
        }
        Ok(())
    }
}
