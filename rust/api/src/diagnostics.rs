//! Aggregate only the declaration metadata provided by the supervisor.
use super::{Query, dependencies};
use serde_json::{Value as V, json};
pub fn project(
    q: &Query,
    one: Option<&V>,
    result: &mut V,
    diagnostics: bool,
) -> Result<(), &'static str> {
    let mut rows = vec![];
    for s in q
        .services
        .iter()
        .filter(|s| one.is_none_or(|v| v["id"] == s["id"]))
    {
        rows.push(s.get("declarations").ok_or("source_unavailable")?);
    }
    rows.sort_by(|a, b| {
        lasso_engine_prototype::locale(
            a["serviceId"].as_str().unwrap_or_default(),
            b["serviceId"].as_str().unwrap_or_default(),
        )
    });
    let mut totals =
        json!({"services":rows.len(),"references":0,"missing":0,"present":0,"malformed":0});
    for key in ["present", "missing", "malformed"] {
        let n = rows
            .iter()
            .map(|r| r["summary"][key].as_u64().unwrap_or(0))
            .sum::<u64>();
        totals[key] = json!(n);
        totals["references"] = json!(totals["references"].as_u64().unwrap() + n);
    }
    if diagnostics {
        let mut dependency = json!({"safety":{}});
        dependencies::project(q, one, &mut dependency);
        result["runtime"] =
            json!({"version":env!("SERVICE_LASSO_BUILD_VERSION"),"serviceCount":rows.len()});
        result["dependencies"] = dependency["summary"].take();
        result["secretReferences"] = totals;
        result["redaction"] = json!({"value":"[REDACTED]","rules":[
          "raw manifest env/globalenv values are not returned",
          "runtime log text is pattern-redacted before MCP responses",
          "route URLs strip username, password, query string, and fragment",
          "secret metadata returns refs, assignment, and rotation state only",
          "guarded action output contains allowlisted targets, effects, status, and correlation metadata only",
          "durable operation output contains allowlisted state, progress, targets, timestamps, and safe summaries only"
        ]});
        result["safety"]["omittedSensitiveFields"] = json!([
            "raw secret values and per-reference metadata",
            "manifest env/globalenv values",
            "runtime command payloads",
            "workspace, service, manifest, config, and log paths"
        ]);
        return Ok(());
    }
    for (key, status) in [
        ("rotationReady", "ready"),
        ("rotationNeedsPolicy", "needs_policy"),
        ("rotationNeedsCapability", "needs_capability"),
        ("rotationNeedsAuthCheck", "needs_auth_check"),
        ("rotationBlocked", "blocked"),
    ] {
        totals[key] = json!(
            rows.iter()
                .flat_map(|r| r["rotation"].as_array().into_iter().flatten())
                .filter(|row| row["status"] == status)
                .count()
        );
    }
    result["broker"] = if let Some(b) = q.services.iter().find(|s| s["id"] == "@secretsbroker") {
        let s = &b["lifecycle"];
        json!({"serviceId":b["id"],"discovered":true,"installed":s["installed"],"configured":s["configured"],"running":s["running"],"availability":if s["running"]==true{"available"}else{"unavailable"}})
    } else {
        json!({"serviceId":null,"discovered":false,"installed":null,"configured":null,"running":null,"availability":"not_discovered"})
    };
    result["lockout"] = json!({"status":"not_queried","reason":"Live broker lockout counts stay on the telemetry bridge; this MCP slice does not fetch KV or lockout payloads."});
    result["summary"] = totals;
    result["services"] = json!(rows);
    result["safety"]["omittedSensitiveFields"] = json!([
        "raw secret values",
        "manifest env/globalenv values",
        "broker KV payloads",
        "tokens",
        "cookies",
        "private keys",
        "recovery material",
        "absolute workspace, manifest, and log paths",
        "live lockout payloads"
    ]);
    Ok(())
}
