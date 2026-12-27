//! History is private to the supervisor. A read cannot cause a probe.
use chrono::{SecondsFormat, Utc};
use lasso_api::{Decision, Query, Role};
use lasso_native::runtime::Runtime;
use serde_json::{Value as V, json};
use std::collections::HashSet;

pub fn read(rt: &Runtime, q: &Query, d: &Decision) -> (u16, V) {
    if q.method != "GET"
        || !matches!(q.role, Role::Observer | Role::Admin)
        || d.status != 200
        || d.effect.is_some()
        || d.result != json!({"httpHistory":true})
    {
        return (403, json!({"error":"permission_denied"}));
    }
    let invalid = || (400, json!({"error":"invalid_request"}));
    let Some(("/api/operator/v2/health-check-samples", raw)) = q.target.split_once('?') else {
        return invalid();
    };
    let mut ids = HashSet::new();
    let mut rows = Vec::new();
    let now = Utc::now();
    for (key, id) in form_urlencoded::parse(raw.as_bytes()) {
        if key != "serviceId" || ids.len() >= 25 || !ids.insert(id.clone()) {
            return invalid();
        }
        let Some(row) = rt.http_history_row(&id, now) else {
            return invalid();
        };
        rows.push(row);
    }
    if rows.is_empty() {
        return invalid();
    }
    let at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    (
        200,
        json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,
        "generatedAt":at,"data":{"observedAt":at,"windowSeconds":900,"rows":rows}}),
    )
}
