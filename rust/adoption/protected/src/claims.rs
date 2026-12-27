//! Generated legacy records only. No decision here permits a new execution.
use super::*;
fn hex(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}
fn uuid(v: &Value, prefix: &str) -> bool {
    v.as_str()
        .and_then(|s| s.strip_prefix(prefix))
        .is_some_and(|s| {
            s.len() == 36
                && s.bytes().enumerate().all(|(i, b)| match i {
                    8 | 13 | 18 | 23 => b == b'-',
                    14 => b == b'4',
                    19 => matches!(b, b'8' | b'9' | b'a' | b'b'),
                    _ => b.is_ascii_hexdigit() && !b.is_ascii_uppercase(),
                })
        })
}
pub(super) fn validate(rows: &[Value], name: &str, receipt: &Value) -> Result<()> {
    ensure!(rows.len() == 2, "unexpected protected claim set");
    let find = |status: &str| {
        rows.iter()
            .find(|r| r["status"] == status)
            .ok_or_else(|| anyhow::anyhow!("missing protected claim"))
    };
    let running = find("running")?;
    let done = find("succeeded")?;
    for row in rows {
        ensure!(
            uuid(&row["operationId"], "mcp-operation-")
                && uuid(&row["correlationId"], "mcp-operation-correlation-")
                && hex(&row["guardedExecutionId"])
                && hex(&row["requestFingerprint"])
                && row["targetIds"] == json!(["protected-demo"])
                && row.get("pendingTerminal") == Some(&Value::Null)
                && ["actorId", "clientId"].iter().all(|k| row[k]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 256)),
            "invalid protected claim"
        );
    }
    ensure!(
        ["operationId", "correlationId", "guardedExecutionId"]
            .iter()
            .all(|k| running[k] != done[k]),
        "ambiguous protected claim"
    );
    ensure!(
        running["phase"] == "preflight"
            && running["action"] == "service_restart"
            && running["progress"] == 5
            && running.get("completedAt") == Some(&Value::Null)
            && running.get("outcome") == Some(&Value::Null),
        "invalid interrupted claim"
    );
    ensure!(
        done["outcome"] == "succeeded"
            && done["action"] == "declared_action_run"
            && done["phase"] == "completed"
            && done["progress"] == 100
            && done["completedAt"].as_str().is_some_and(|s| !s.is_empty()),
        "invalid completed claim"
    );
    let execution = done["guardedExecutionId"].as_str().unwrap();
    let response = &receipt["response"];
    // Guarded-action and durable operation fingerprints cover different requests.
    ensure!(
        name == format!("workspace/.service-lasso/mcp/idempotency/{execution}.json")
            && receipt["keyId"] == format!("mcp-idempotency-{}", &execution[..32])
            && receipt["keyId"] == response["idempotency"]["keyId"]
            && response["idempotency"]["replayed"] == false
            && hex(&receipt["requestFingerprint"])
            && receipt.get("pendingResponse") == Some(&Value::Null)
            && ["actorId", "clientId", "correlationId", "status"]
                .iter()
                .all(|k| receipt[k] == done[k])
            && ["action", "status", "correlationId"]
                .iter()
                .all(|k| response[k] == done[k])
            && response["ok"] == true
            && response["preflight"]["targets"] == done["targetIds"],
        "unbound protected receipt"
    );
    Ok(())
}
pub(super) fn lookup(rows: &[Value], request: &Value) -> &'static str {
    if request.as_object().is_none_or(|o| o.len() != 6) {
        return "conflict";
    }
    let Some(row) = rows
        .iter()
        .find(|row| row["guardedExecutionId"] == request["guardedExecutionId"])
    else {
        return "conflict";
    };
    if ![
        "actorId",
        "clientId",
        "action",
        "targetIds",
        "requestFingerprint",
    ]
    .iter()
    .all(|k| row[k] == request[k])
    {
        return "conflict";
    }
    match row["status"].as_str() {
        Some("succeeded") => "completed",
        Some("running") => "interrupted",
        _ => "conflict",
    }
}
