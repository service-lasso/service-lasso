//! Policy classification only. The owner retains the page store and raw edits.
use super::{Query, Role};
use serde_json::{Value as V, json};
pub const INBOX: &str = "/api/operator/v2/inbox";
pub fn target(target: &str) -> bool {
    let path = target.split('?').next().unwrap_or_default();
    path == INBOX || path.starts_with("/api/operator/v2/inbox/")
}
pub fn allowed(q: &Query) -> bool {
    let path = q.target.split('?').next().unwrap_or_default();
    if path == INBOX {
        q.method == "GET" && matches!(q.role, Role::Admin | Role::Observer)
    } else {
        q.method == "PATCH" && q.role == Role::Admin && target(path)
    }
}
pub fn advertise(q: &Query, data: &mut V) {
    let raw = q.target.split_once('?').map(|(_, s)| s).unwrap_or_default();
    let mut cap = data["capabilities"][0].clone();
    let Some(caps) = data["capabilities"].as_array_mut() else {
        return;
    };
    cap["id"] = json!("read_inbox");
    caps.push(cap.clone());
    if url::form_urlencoded::parse(raw.as_bytes())
        .find(|(k, _)| k == "mutations")
        .is_some_and(|(_, v)| v == "cas")
    {
        cap["requiredProfile"] = json!("operator");
        cap["bindingRequirements"] = json!(["projection_revision"]);
        cap["requiredScopes"] = json!(["service-lasso:read", "service-lasso:config:write"]);
        if q.role != Role::Admin {
            cap["availability"] =
                json!({"supported":true,"available":false,"reasonCode":"permission_denied"});
        }
        for id in ["inbox_mark_read", "inbox_set_visibility"] {
            cap["id"] = json!(id);
            caps.push(cap.clone());
        }
    }
}
