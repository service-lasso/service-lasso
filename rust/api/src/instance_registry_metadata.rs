//! Supplied registry metadata only. Nonterminal rows need a separate source authority.
use anyhow::{Result, ensure};
use serde_json::{Value, json};

fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key)?.as_str().filter(|value| !value.is_empty())
}
fn integer(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|value| value.is_finite() && value.fract() == 0.0 && *value != 0.0)
}
pub fn terminal_facts(registry: Value) -> Result<Vec<Value>> {
    let Some(rows) = registry.get("instances").and_then(Value::as_array) else {
        return Ok(vec![]);
    };
    ensure!(rows.len() <= 4096, "registry row limit");
    let mut facts = Vec::new();
    for row in rows {
        let (Some(id), Some(_services), Some(_workspace), Some(url), Some(started), Some(updated)) = (
            text(row, "instanceId"),
            text(row, "servicesRoot"),
            text(row, "workspaceRoot"),
            text(row, "apiUrl"),
            text(row, "startedAt"),
            text(row, "updatedAt"),
        ) else {
            continue;
        };
        // A present empty heartbeat is invalid; only a non-string/missing value falls back.
        let heartbeat = row
            .get("heartbeatAt")
            .and_then(Value::as_str)
            .unwrap_or(updated);
        let Some(port) = row.get("apiPort").and_then(integer) else {
            continue;
        };
        if heartbeat.is_empty() || row.get("pid").and_then(integer).is_none() {
            continue;
        }
        let status = row
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("active");
        let inactive = matches!(status, "stale" | "unknown");
        let phase = row
            .get("phase")
            .and_then(Value::as_str)
            .filter(|phase| {
                matches!(
                    *phase,
                    "starting" | "running" | "stopping" | "stopped" | "failed" | "superseded"
                )
            })
            .unwrap_or(if inactive { "stopped" } else { "running" });
        ensure!(
            matches!(phase, "stopped" | "failed" | "superseded")
                || status == "stale"
                    && row.get("staleReason").and_then(Value::as_str) == Some("stopped"),
            "process ownership observations unavailable"
        );
        // Ports outside the URL domain can only project a null origin; retain no raw number.
        let port = if (1.0..=65535.0).contains(&port) {
            port as i64
        } else {
            -1
        };
        facts.push(json!({"instanceId":id,"apiUrl":url,"apiPort":port,
            "startedAt":started,"heartbeatAt":heartbeat,"status":"stale"}));
    }
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> Value {
        json!({"instanceId":"sl_0123456789abcdef","servicesRoot":"/PRIVATE/catalog",
            "workspaceRoot":"/PRIVATE/work","apiUrl":"http://127.0.0.1:5050",
            "apiPort":5050,"pid":123,"startedAt":"2026-12-27T00:00:00Z",
            "updatedAt":"2026-12-27T00:00:01Z","phase":"stopped"})
    }
    #[test]
    fn terminal_classification_never_needs_private_paths_or_process_observations() {
        let facts = terminal_facts(json!({"instances":[null,{},row()]})).unwrap();
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0]["status"], "stale");
        assert_eq!(facts[0]["heartbeatAt"], "2026-12-27T00:00:01Z");
        assert!(!serde_json::to_string(&facts).unwrap().contains("PRIVATE"));
        let mut nonterminal = row();
        nonterminal["phase"] = json!("running");
        assert!(terminal_facts(json!({"instances":[row(),nonterminal]})).is_err());
    }
    #[test]
    fn empty_heartbeat_and_zero_pid_filter_while_unsupported_shape_is_empty() {
        assert!(
            terminal_facts(json!({"instances":false}))
                .unwrap()
                .is_empty()
        );
        for (key, value) in [("heartbeatAt", json!("")), ("pid", json!(0))] {
            let mut invalid = row();
            invalid[key] = value;
            assert!(
                terminal_facts(json!({"instances":[invalid]}))
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
