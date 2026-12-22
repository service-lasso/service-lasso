//! Services arrive in dependency order from the supervisor. Filter only
//! after computing global counters and dependency relationships.
use super::Query;
use serde_json::{Value as V, json};
use std::collections::BTreeMap;
pub fn project(q: &Query, selection: Option<&V>, result: &mut V) {
    let mut rows = BTreeMap::<String, V>::new();
    for s in &q.services {
        let id = s["id"].as_str().unwrap_or_default();
        let state = &s["lifecycle"];
        let deps = s["dependencies"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut dependencies = vec![];
        let mut missing = vec![];
        let mut blocked = None;
        for d in deps.iter().filter_map(V::as_str) {
            let (readiness, reason) = if let Some(row) = rows.get(d) {
                (
                    row["readiness"].as_str().unwrap_or("blocked"),
                    row["blockingReason"].clone(),
                )
            } else {
                missing.push(d);
                ("blocked", json!("missing_dependency"))
            };
            let ready = matches!(readiness, "running" | "ready");
            if !ready && blocked.is_none() {
                blocked = Some(format!("Dependency {d} is {readiness}."));
            }
            dependencies.push(
                json!({"serviceId":d,"readiness":readiness,"ready":ready,"blockingReason":reason}),
            );
        }
        let (status, reason, message, next) = if s["enabled"] == false {
            (
                "disabled",
                "disabled",
                "Service is disabled in service.json.".into(),
                "Enable the service before including it in baseline start.",
            )
        } else if !missing.is_empty() {
            (
                "blocked",
                "missing_dependency",
                format!("Missing dependency manifest: {}.", missing.join(", ")),
                "Add or restore the missing dependency manifest.",
            )
        } else if state["installed"] != true {
            (
                "blocked",
                "not_installed",
                "Service has not been installed.".into(),
                "Run install for this service.",
            )
        } else if state["configured"] != true {
            (
                "blocked",
                "not_configured",
                "Service has not been configured.".into(),
                "Run config for this service.",
            )
        } else if let Some(port) = s["occupiedPort"].as_u64() {
            (
                "blocked",
                "port_occupied",
                format!("Port {port} is already occupied."),
                "Free the occupied port or change the service port before start.",
            )
        } else if state["retryPending"] == true
            || (state["running"] == true && state["healthy"] != true)
        {
            (
                "degraded",
                "unhealthy",
                "Service is not ready.".into(),
                "Inspect health and recovery evidence before restarting.",
            )
        } else if state["running"] == true {
            ("running", "", "".into(), "No start action is required.")
        } else if let Some(message) = blocked {
            (
                "blocked",
                "dependency_not_ready",
                message,
                "Start or repair blocking dependencies first.",
            )
        } else {
            ("ready", "", "".into(), "Service is ready to start.")
        };
        let dependents: Vec<_> = q
            .services
            .iter()
            .filter(|r| {
                r["dependencies"]
                    .as_array()
                    .is_some_and(|d| d.contains(&s["id"]))
            })
            .map(|r| &r["id"])
            .collect();
        let blockers: Vec<_> = (!message.is_empty())
            .then_some(message)
            .into_iter()
            .collect();
        rows.insert(id.to_string(),json!({"serviceId":id,"readiness":status,"blockingReason":(!reason.is_empty()).then_some(reason),"blockers":blockers,"nextAction":next,"dependencies":dependencies,"dependents":dependents}));
    }
    let count = |s: &str| rows.values().filter(|r| r["readiness"] == s).count();
    let enabled = rows.len() - count("disabled");
    let status = if count("blocked") > 0 {
        "blocked"
    } else if count("degraded") > 0 {
        "degraded"
    } else if enabled > 0 && enabled == count("running") {
        "running"
    } else {
        "startable"
    };
    result["summary"] = json!({"status":status,"totalServices":rows.len(),"enabledServices":enabled,"runningServices":count("running"),"startableServices":count("ready"),"disabledServices":count("disabled"),"blockedServices":count("blocked"),"degradedServices":count("degraded")});
    result["services"] = V::Array(
        rows.into_values()
            .filter(|r| selection.is_none_or(|s| s["id"] == r["serviceId"]))
            .collect(),
    );
    result["safety"]["omittedSensitiveFields"] = json!([
        "endpoint URLs",
        "health payload details that contain local paths"
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;
    #[test]
    fn filtered_status_keeps_parent_and_global_blockers() {
        let q = Query {
            epoch: 1,
            revision: 1,
            request_id: "test".into(),
            role: Role::McpReader,
            method: "POST".into(),
            target: "/api/mcp".into(),
            body: V::Null,
            digest: String::new(),
            binding: String::new(),
            audit: vec![],
            services: vec![
                json!({"id":"db","enabled":true,"dependencies":[],"occupiedPort":4321,"lifecycle":{"installed":true,"configured":true,"running":false}}),
                json!({"id":"web","enabled":true,"dependencies":["db"],"lifecycle":{"installed":true,"configured":true,"running":false}}),
                json!({"id":"disabled","enabled":false,"dependencies":[]}),
            ],
        };
        let mut out = json!({"safety":{}});
        project(&q, Some(&q.services[1]), &mut out);
        assert_eq!(out["summary"]["blockedServices"], 2);
        assert_eq!(out["summary"]["disabledServices"], 1);
        assert_eq!(out["services"].as_array().unwrap().len(), 1);
        assert_eq!(out["services"][0]["blockingReason"], "dependency_not_ready");
        assert_eq!(
            out["services"][0]["dependencies"][0]["blockingReason"],
            "port_occupied"
        );
    }
}
