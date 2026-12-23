//! The Admin DTO contains only bounded counters. Never forward exporter, attributes,
//! trace identifiers, upstream headers or arbitrary strings to the dashboard.
use super::{Client, Error};
use serde_json::{Value, json};

impl Client {
    pub async fn telemetry(&self) -> Result<Value, Error> {
        let raw = tokio::time::timeout(self.deadline, self.connect("/v1/telemetry"))
            .await
            .map_err(|_| Error::Timeout)??;
        let raw = lasso_state::decode_bounded_json(&raw).map_err(|_| Error::InvalidResponse)?;
        project(&raw).ok_or(Error::InvalidResponse)
    }
}

fn count(v: &Value) -> Option<u64> {
    v.as_u64().filter(|n| *n <= 9_007_199_254_740_991)
}
fn rows(v: &Value, fields: &[&str]) -> Option<Value> {
    let rows = v.as_array()?;
    if rows.len() > 1024 {
        return None;
    }
    let mut out = Vec::new();
    for row in rows {
        if row.as_object()?.len() != fields.len() + 1 {
            return None;
        }
        let mut item = json!({"count":count(&row["count"])?});
        for &key in fields {
            let label = row[key].as_str()?;
            let valid = match key {
                "operation" => matches!(
                    label,
                    "key_initialize"
                        | "lifecycle_status"
                        | "recovery_policy_status"
                        | "root_identity_created"
                        | "setup_completed"
                        | "supplied_key_used"
                        | "vault_created"
                        | "resolve"
                        | "create"
                        | "update"
                        | "rotate"
                        | "delete"
                        | "list"
                        | "reveal"
                        | "key_status"
                        | "launch_lease_issue"
                        | "telemetry"
                ),
                "outcome" => matches!(
                    label,
                    "ready"
                        | "setup_needed"
                        | "denied"
                        | "unavailable"
                        | "allowed"
                        | "blocked"
                        | "failed"
                        | "not_found"
                        | "resolved"
                ),
                "state" => matches!(
                    label,
                    "connected" | "disconnected" | "unavailable" | "disabled"
                ),
                "id" => label == "local",
                "auditStatus" => matches!(label, "audit_recorded" | "audit_failed"),
                _ => false,
            };
            if !valid {
                return None;
            }
            item[key] = json!(label);
        }
        out.push(item);
    }
    Some(Value::Array(out))
}

fn project(v: &Value) -> Option<Value> {
    let stamp = v["generatedAt"].as_str()?;
    if v["serviceId"] != "@secretsbroker"
        || v["apiVersion"] != "secretsbroker.local/v1"
        || v["contractVersion"] != "service-lasso.secretsbroker.telemetry-preview.v1"
        || v["outcome"] != "ready"
        || v["safety"] != json!({"lowCardinalityLabels":true,"valueMaterialIncluded":false})
        || !(20..=30).contains(&stamp.len())
        || !stamp.ends_with('Z')
        || !stamp
            .bytes()
            .all(|b| b.is_ascii_digit() || b"-:.TZ".contains(&b))
    {
        return None;
    }
    let c = &v["counters"];
    if c.as_object()?.len() != 7 {
        return None;
    }
    let states = &["id", "state", "outcome"];
    Some(json!({
        "serviceId":v["serviceId"],"apiVersion":v["apiVersion"],"contractVersion":v["contractVersion"],
        "outcome":v["outcome"],"generatedAt":stamp,"safety":v["safety"],
        "counters":{
            "localApiAuthFailures":count(&c["localApiAuthFailures"])?,"activeLockouts":count(&c["activeLockouts"])?,
            "operations":rows(&c["operations"],&["operation","outcome"])?,
            "policyDecisions":rows(&c["policyDecisions"],&["outcome"])?,
            "providerStates":rows(&c["providerStates"],states)?,"sourceStates":rows(&c["sourceStates"],states)?,
            "auditRecords":rows(&c["auditRecords"],&["auditStatus","outcome"])?,
        }
    }))
}
