//! Closed workspace-read projections. Missing producers never imply empty data.
use super::{Decision, Query, Role};
use serde_json::json;

pub fn kind(path: &str) -> Option<&'static str> {
    match path {
        "/api/runtime/instance" => Some("runtime-instance"),
        "/api/network" => Some("network"),
        "/api/metrics" => Some("lifetime-metrics"),
        "/api/operator/inbox/counts" => Some("operator-inbox"),
        _ => None,
    }
}
pub(super) fn read(q: &Query, path: &str) -> Option<Decision> {
    let kind = kind(path)?;
    if !matches!(q.role, Role::Admin | Role::Observer) {
        return Some(q.reject(403, "permission_denied"));
    }
    let source = &q.body["observability"];
    if source["kind"] != kind || source["available"] != true || !source["value"].is_object() {
        let reason = match source["reason"].as_str() {
            Some("projection_too_large") => "projection_too_large",
            Some("unsupported_network_source") => "unsupported_network_source",
            Some("producer_uninitialized") => "producer_uninitialized",
            _ => "source_unavailable",
        };
        return Some(q.response(503, json!({"error":"observability_source_unavailable","code":"observability_source_unavailable","source":{"kind":kind,"available":false,"reason":reason,"limitBytes":32768}})));
    }
    Some(q.response(200, source["value"].clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn query(role: Role) -> Query {
        Query {
            epoch: 1,
            revision: 1,
            request_id: "read-proof".into(),
            role,
            method: "GET".into(),
            target: "/api/network?view=home".into(),
            body: json!({"observability":{"kind":"network","available":true,"value":{"services":[]}}}),
            services: vec![],
            audit: vec![],
            digest: "catalog-digest".into(),
            binding: "owned-session".into(),
        }
    }
    #[test]
    fn workspace_read_roles_do_not_gain_mutation_or_uninitialized_success() {
        for role in [Role::Admin, Role::Observer] {
            let mut q = query(role);
            assert_eq!(q.decide().unwrap().status, 200);
            q.body = serde_json::Value::Null;
            let missing = q.decide().unwrap();
            assert_eq!(missing.status, 503);
            assert_eq!(missing.result["source"]["available"], false);
            q.method = "PUT".into();
            assert_eq!(q.decide().unwrap().status, 405);
        }
        assert_eq!(query(Role::Anonymous).decide().unwrap().status, 401);
        for role in [
            Role::McpReader,
            Role::AuditReader,
            Role::LogReader,
            Role::Lifecycle,
            Role::Configuration,
        ] {
            assert_eq!(query(role).decide().unwrap().status, 403);
        }
    }
}
