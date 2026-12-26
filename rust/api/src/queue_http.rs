//! Request classification is shared by worker and owner. No edit values leave the owner.
use super::{Query, Role};
use serde_json::{Value as V, json};
const BASE: &str = "/api/operator/v2/queue";
pub fn private(target: &str, body: &V) -> bool {
    let path = target.split('?').next().unwrap_or_default();
    path == BASE
        || path.starts_with("/api/operator/v2/queue/")
        || path == "/api/operator/actions/record"
        || path.starts_with("/api/operator/v2/operations/queue-operation-")
        || (path.starts_with("/api/operator/v2/services/")
            && path.ends_with("/execute")
            && body["planId"]
                .as_str()
                .is_some_and(|p| p.starts_with("queue-plan-")))
}
pub fn classified(q: &Query) -> bool {
    private(&q.target, &q.body)
        || (q.target.starts_with("/api/operator/v2/services/")
            && q.target.ends_with("/execute")
            && q.body == json!({"queueExecution":true}))
}
pub fn permitted(q: &Query) -> bool {
    if q.method == "GET" && q.target.split('?').next() == Some(BASE) {
        return matches!(q.role, Role::Admin | Role::Observer);
    }
    q.role == Role::Admin
        && !q.target.contains('?')
        && (q.method == "POST"
            || (q.method == "GET"
                && q.target
                    .starts_with("/api/operator/v2/operations/queue-operation-")))
}
pub fn advertise(q: &Query, data: &mut V) {
    let raw = q.target.split_once('?').map(|(_, s)| s).unwrap_or_default();
    let option = |key: &str, value: &str| {
        url::form_urlencoded::parse(raw.as_bytes())
            .find(|(k, _)| k == key)
            .is_some_and(|(_, v)| v == value)
    };
    let mut cap = data["capabilities"][0].clone();
    let Some(caps) = data["capabilities"].as_array_mut() else {
        return;
    };
    cap["id"] = json!("read_queue");
    caps.push(cap.clone());
    cap["requiredProfile"] = json!("operator");
    cap["bindingRequirements"] = json!(["projection_revision"]);
    if q.role != Role::Admin {
        cap["availability"] =
            json!({"supported":true,"available":false,"reasonCode":"permission_denied"});
    }
    if option("mutations", "cas") {
        cap["requiredScopes"] = json!(["service-lasso:read", "service-lasso:config:write"]);
        for id in ["queue_acknowledge", "queue_defer"] {
            cap["id"] = json!(id);
            caps.push(cap.clone());
        }
    }
    if option("plans", "queue") {
        cap["id"] = json!("queue_plan_execute");
        cap["confirmationPolicy"] = json!("required");
        cap["requiredScopes"] = json!(["service-lasso:read", "service-lasso:lifecycle:write"]);
        caps.push(cap);
    }
}
