//! Admission of externally delivered action occurrences. No local recurrence.
use serde_json::Value;

pub(crate) fn admit(action: &Value, body: &Value) -> Result<(), (u16, &'static str)> {
    if ["workflowId", "scheduleId"].iter().any(|k| {
        body.get(*k)
            .is_some_and(|v| v.as_str().is_none_or(|v| v.trim().is_empty()))
    }) {
        return Err((400, "invalid_body"));
    }
    let schedule_id = body["scheduleId"].as_str().filter(|v| !v.is_empty());
    if body["workflowId"].as_str().is_none_or(str::is_empty) || schedule_id.is_none() {
        return Err((400, "scheduled_metadata_required"));
    }
    let schedules = action["schedules"]
        .as_object()
        .filter(|s| !s.is_empty())
        .ok_or((409, "scheduled_action_not_configured"))?;
    let declaration = schedules
        .get(schedule_id.unwrap())
        .filter(|s| s.is_object())
        .ok_or((404, "unknown_action_schedule"))?;
    if declaration["enabled"] == false {
        return Err((409, "disabled_action_schedule"));
    }
    if declaration.get("enabled").is_some_and(|v| !v.is_boolean())
        || declaration["cron"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        || declaration
            .get("timezone")
            .is_some_and(|tz| !tz.is_string())
        || declaration
            .get("concurrencyPolicy")
            .is_some_and(|v| v != "skip-if-running")
        || declaration
            .get("failurePolicy")
            .is_some_and(|v| v != "record")
    {
        return Err((409, "unsupported_schedule"));
    }
    if action["manualOnly"] == true {
        return Err((409, "manual_only_action"));
    }
    let empty = serde_json::json!({});
    if body.get("params").unwrap_or(&empty) != declaration.get("parameters").unwrap_or(&empty) {
        return Err((409, "schedule_parameter_mismatch"));
    }
    Ok(())
}

/// Only the authenticated command owner may dispatch this declaration.
/// A caller-supplied label alone is not a grant.
pub fn external_occurrence<'a>(
    role: crate::Role,
    action: &Value,
    body: &Value,
    request: &'a crate::action_requests::Request,
) -> anyhow::Result<lasso_native::runtime::CommandOrigin<'a>> {
    use crate::action_requests::Source;
    use anyhow::{Context, ensure};
    use lasso_native::runtime::CommandOrigin;
    ensure!(
        role == crate::Role::Admin
            && request.confirmed
            && body.get("actor").is_none()
            && request.payload.is_none()
            && request.step_id.is_none()
            && request.parent_action_id.is_none(),
        "external action denied"
    );
    let id = |s: &&str| {
        !s.is_empty()
            && s.len() <= 200
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
    };
    let workflow = request
        .workflow_id
        .as_deref()
        .filter(id)
        .context("workflow required")?;
    let schedule = request
        .schedule_id
        .as_deref()
        .filter(id)
        .context("schedule required")?;
    ensure!(
        body["workflowId"] == workflow
            && body["scheduleId"] == schedule
            && admit(action, body).is_ok(),
        "inactive schedule"
    );
    match request.source {
        Source::Dagu => Ok(CommandOrigin::Dagu { workflow, schedule }),
        Source::Scheduler => Ok(CommandOrigin::DeclaredSchedule { workflow, schedule }),
        Source::Manual => anyhow::bail!("not an external occurrence"),
    }
}
