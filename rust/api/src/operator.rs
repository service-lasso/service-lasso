//! Only the supervisor consumes confirmations and writes operation receipts.
//! Both sides classify the exact route before any effect can be committed.
use crate::{Query, Role};
use serde_json::{Value as V, json};

pub const ACTIONS: [&str; 8] = [
    "service_install",
    "service_configure",
    "service_start",
    "service_stop",
    "service_restart",
    "update_check",
    "update_download",
    "service_reload",
];
pub fn verb(s: &str) -> Option<&str> {
    s.strip_prefix("service_")
        .filter(|a| matches!(*a, "start" | "stop" | "restart" | "configure"))
}
pub fn route(q: &Query) -> Option<(String, &str)> {
    if matches!(q.role, Role::Admin | Role::Observer) {
        if q.method == "GET" && q.target.split('?').next() == Some("/api/operator/v2/catalog") {
            return Some((String::new(), "catalog-list"));
        }
        if let Some(tail) = q.target.strip_prefix("/api/operator/v2/catalog/") {
            let (package, route) = tail.split_once("/install/")?;
            let id = package.replace("%40", "@");
            lasso_native::manifest::part(&id).ok()?;
            return match (q.method.as_str(), route) {
                ("GET", "availability") => Some((id, "catalog-availability")),
                ("POST", "preview") => Some((id, "catalog-preview")),
                ("POST", "execute") => Some((id, "catalog-execute")),
                _ => None,
            };
        }
    }
    if matches!(q.role, Role::Admin | Role::Observer)
        && q.method == "GET"
        && q.target == "/api/operator/v2/register/availability"
    {
        return Some((String::new(), "registration-availability"));
    }
    if q.role == Role::Admin {
        match (q.method.as_str(), q.target.as_str()) {
            ("POST", "/api/operator/v2/register/preview") => {
                return Some((String::new(), "registration-preview"));
            }
            ("POST", "/api/operator/v2/register/execute") => {
                return Some((String::new(), "registration-execute"));
            }
            _ => (),
        }
        if q.method == "GET"
            && let Some(raw) = q.target.strip_prefix("/api/operator/v2/operations/sro_")
            && raw.len() == 32
            && raw.bytes().all(|v| v.is_ascii_hexdigit())
        {
            return Some((format!("sro_{raw}"), "registration-read"));
        }
    }
    if matches!(q.role, Role::Admin | Role::Observer)
        && q.method == "GET"
        && q.target.split('?').next() == Some("/api/operator/v2/secrets-broker")
    {
        return Some((String::new(), "broker-inventory"));
    }
    if matches!(q.role, Role::Admin | Role::Observer)
        && q.method == "GET"
        && matches!(
            q.target.split('?').next(),
            Some(
                "/api/operator/v2/network"
                    | "/api/operator/v2/routes"
                    | "/api/operator/v2/installed"
                    | "/api/operator/v2/security"
                    | "/api/operator/v2/mcp"
            )
        )
    {
        return Some((
            String::new(),
            match q.target.split('?').next().unwrap() {
                "/api/operator/v2/security" => "security",
                "/api/operator/v2/mcp" => "mcp",
                "/api/operator/v2/network" => "network",
                "/api/operator/v2/routes" => "routes",
                _ => "installed",
            },
        ));
    }
    if let Some(route) = crate::config_history::route(q) {
        return Some(route);
    }
    if q.role == Role::Admin && q.method == "GET" {
        let path = q.target.split('?').next()?;
        if let Some(raw) = path
            .strip_prefix("/api/operator/v2/services/")
            .and_then(|tail| tail.strip_suffix("/logs"))
        {
            let id = raw.replace("%40", "@");
            if q.services.iter().any(|s| s["id"] == id) {
                return Some((id, "logs"));
            }
        }
    }
    if q.role == Role::Observer
        && q.method == "GET"
        && let Some(raw) = q
            .target
            .strip_prefix("/api/operator/v2/services/")
            .and_then(|v| v.strip_suffix("/update-form"))
    {
        let id = raw.replace("%40", "@");
        if q.services.iter().any(|s| s["id"] == id) {
            return Some((id, "update-form"));
        }
    }
    if q.role == Role::Observer
        && q.method == "GET"
        && let Some(raw) = q
            .target
            .strip_prefix("/api/operator/v2/services/")
            .and_then(|s| s.strip_suffix("/removal-form"))
    {
        let id = raw.replace("%40", "@");
        if q.services.iter().any(|s| s["id"] == id) {
            return Some((id, "removal-form"));
        }
    }
    if q.role != Role::Admin || q.target.contains('?') {
        return None;
    }
    let tail = q.target.strip_prefix("/api/operator/v2/")?;
    if let Some(op) = tail.strip_prefix("operations/") {
        let (id, action) = op.split_once('/').unwrap_or((op, "read"));
        if id.starts_with("mcp-operation-")
            && id.len() == 46
            && id[14..].bytes().all(|c| c.is_ascii_hexdigit())
            && ((action == "read" && q.method == "GET" && op == id)
                || (action == "cancel" && q.method == "POST"))
        {
            return Some((id.to_string(), action));
        }
        return None;
    }
    let (id, action) = tail.strip_prefix("services/")?.split_once('/')?;
    let id = id.replace("%40", "@");
    let removal_replay = q.method == "POST"
        && action == "execute"
        && q.body["actionId"] == "service_remove_retain_data"
        && !id.is_empty()
        && id.len() <= 256
        && !id.starts_with(['.', '@'])
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if !removal_replay && !q.services.iter().any(|s| s["id"] == id) {
        return None;
    }
    match (q.method.as_str(), action) {
        (
            "GET",
            "lifecycle-availability"
            | "action-form"
            | "setup-form"
            | "update-form"
            | "config-form"
            | "removal-form",
        )
        | ("POST", "preview" | "execute" | "config-preview") => Some((id, action)),
        _ => None,
    }
}
pub fn available() -> V {
    json!({"supported":true,"available":true,"reasonCode":null})
}
pub fn can_configure(q: &Query, id: &str) -> bool {
    q.services.iter().find(|s| s["id"] == id).is_some_and(|s| {
        let state = &s["lifecycle"];
        state["installed"] == true && state["running"] == false && state["retryPending"] == false
    })
}
pub fn availability(q: &Query, id: &str) -> V {
    let mut caps = vec![];
    let mut bindings = vec![];
    for action in ACTIONS {
        let configuring = action == "service_configure";
        let enabled = verb(action).is_some()
            && (!configuring || can_configure(q, id))
            && (action != "service_restart"
                || q.body.get("restartDoctorAvailability").is_none()
                || (q.body["restartDoctorAvailability"]["id"] == id
                    && q.body["restartDoctorAvailability"]["available"] == true));
        let state = if enabled {
            available()
        } else if configuring {
            json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"})
        } else {
            json!({"supported":true,"available":false,"reasonCode":"source_unavailable"})
        };
        caps.push(json!({"id":action,"availability":state,"requiredProfile":"operator","requiredScopes":["service-lasso:read","service-lasso:lifecycle:write"],"confirmationPolicy":"required","bindingRequirements":["definition_revision","runtime_generation","model_epoch"]}));
        bindings.push(json!({"actionId":action,"availability":state,"expectedRevision":enabled.then_some(&q.digest)}));
    }
    json!({"serviceId":id,"definitionRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"capabilities":caps,"mutationBindings":bindings,"availability":available()})
}

/// Describe a plan only after independent action and actor admission.
/// A native artifact install leaves configuration to a separate operation.
pub fn preview_effect(action: &str, id: &str) -> Option<&'static str> {
    Some(match action {
        "service_install" => "install_runtime",
        "service_configure" => "materialize_config",
        "service_start" | "runtime_start_all" => "start_runtime",
        "service_stop" | "runtime_stop_all" => "stop_runtime",
        "service_restart" => "restart_runtime",
        "service_reload" | "runtime_reload" => "reload_runtime",
        "runtime_set_autostart" if id == "startup-on" => "enable_autostart",
        "runtime_set_autostart" if id == "startup-off" => "disable_autostart",
        "setup_step_run" => "run_setup",
        "update_check" => "check_update",
        "update_download" => "download_update",
        "update_install" => "install_update",
        _ => return None,
    })
}
