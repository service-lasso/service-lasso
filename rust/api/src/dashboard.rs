//! Service Admin read projections. Only supervisor-provided public fields
//! leave the gateway. Never infer browser mutation authority from visibility.
use super::{Decision, Query};
#[path = "http.rs"]
mod http;
use serde_json::{Value as V, json};

fn status(s: &V) -> &'static str {
    if s["lifecycle"]["running"] != true {
        "stopped"
    } else if s["lifecycle"]["healthy"] == true {
        "running"
    } else {
        "degraded"
    }
}
fn row(q: &Query, s: &V, now: &str) -> V {
    let id = &s["id"];
    let related = |other: &V, relation: &str| json!({"id":other["id"],"name":other["name"],"status":status(other),"relation":relation});
    let depends = |a: &V, b: &V| {
        a["dependencies"]
            .as_array()
            .is_some_and(|v| v.contains(&b["id"]))
    };
    let dependencies: Vec<_> = q
        .services
        .iter()
        .filter(|o| depends(s, o))
        .map(|o| related(o, "depends_on"))
        .collect();
    let dependents: Vec<_> = q
        .services
        .iter()
        .filter(|o| depends(o, s))
        .map(|o| related(o, "dependent"))
        .collect();
    let state = &s["lifecycle"];
    let current = status(s);
    let (health, summary) = match current {
        "running" => ("healthy", "Service is running."),
        "degraded" => ("warning", "A health check failed."),
        _ => ("critical", "Service is stopped."),
    };
    let seconds = state["uptimeMs"].as_u64().unwrap_or(0) / 1000;
    let uptime = format!(
        "{}h {}m {}s",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    let mut record = json!({
        "id":id,"name":s["name"],"status":current,"favorite":false,"note":summary,
        "links":[],"installed":state["installed"],"role":s["role"],
        "runtimeHealth":{"state":current,"health":health,"uptime":uptime,"lastCheckAt":now,"lastRestartAt":null,"summary":summary,"pid":state["pid"],"runId":null},
        "healthchecks":[],"endpoints":[],
        "metadata":{"serviceType":s["role"],"runtime":"native","version":s["version"].as_str().unwrap_or("unversioned"),"build":"manifest-only","packageId":id,"profile":"develop"},
        "dependencies":dependencies,"dependents":dependents,
        "environmentVariables":[],"recentLogs":[],"actions":[]
    });
    if s["customIsolation"] != true {
        record["isolation"] = json!({"declaredMode":"direct","effectiveMode":"direct","require":"none","workspace":[],"limitsEnforced":false,"degradeReasons":[],"startBlocked":false});
    }
    record
}
pub fn read(q: &Query) -> Decision {
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let path = q.target.split('?').next().unwrap_or("");
    if let Some(raw) = path.strip_prefix("/api/dashboard/services/") {
        let Some(id) = http::service_id(raw) else {
            return q.reject(400, "invalid_request");
        };
        return match q.services.iter().find(|s| s["id"] == id) {
            Some(s) => q.response(200, json!({"service":row(q,s,&now)})),
            None => q.reject(404, "unknown_service"),
        };
    }
    if !matches!(path, "/api/dashboard" | "/api/dashboard/services") {
        return q.reject(404, "unsupported_route");
    }
    let services: Vec<_> = q.services.iter().map(|s| row(q, s, &now)).collect();
    if path == "/api/dashboard/services" {
        return q.response(200, json!({"services":services}));
    }
    let count = |s: &str| services.iter().filter(|row| row["status"] == s).count();
    let problems: Vec<_> = services
        .iter()
        .filter(|s| s["status"] != "running")
        .collect();
    let mut warnings = vec![];
    if count("degraded") > 0 {
        warnings.push("One or more services are degraded and need attention.")
    }
    if count("stopped") > 0 {
        warnings.push("At least one managed service is currently stopped.")
    }
    q.response(200,json!({"summary":{
        "runtime":{"status":if warnings.is_empty(){"healthy"}else{"warning"},"warningCount":warnings.len(),"lastReloadedAt":now},
        "servicesTotal":services.len(),"servicesRunning":count("running"),"servicesAvailable":0,"servicesDegraded":count("degraded"),"servicesStopped":count("stopped"),
        "installedCount":services.iter().filter(|s|s["installed"]==true).count(),"networkExposureCount":0,
        "warnings":warnings,"favorites":[],"others":services,"problemServices":problems,
        "updateNotifications":{"latestCount":0,"availableCount":0,"downloadedCount":0,"deferredCount":0,"failedCount":0,"messages":[]},
        "recoveryNotifications":{"monitorAttentionCount":0,"doctorBlockedCount":0,"hookBlockedCount":0,"restartFailureCount":0,"messages":[]}
    }}))
}
