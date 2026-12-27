//! Admin-only local projection. Worker authorizes an opaque route, never private output.
use super::*;
#[path = "diagnostics_bundle/stopped.rs"]
mod stopped;
use lasso_native::diagnostics::{excerpt, redact};
use lasso_native::runtime::inbox::Fact;
use lasso_process::output::Stream;

fn output(rt: &mut Runtime, id: &str) -> Result<V> {
    if !rt.running(id) {
        return Ok(V::Null);
    }
    let Some(window) = rt.private_output(id)?.output.filter(|w| w.dropped == 0) else {
        return Ok(V::Null);
    };
    let root = rt.inventory.root.join(id);
    let root = root.to_str().context("non-UTF8 root")?;
    let workspace = rt.workspace_root().to_str().context("workspace")?;
    let mut logs = Vec::new();
    for (kind, stream) in [("stdout", Stream::Stdout), ("stderr", Stream::Stderr)] {
        let mut text = String::new();
        for event in window.events.iter().filter(|row| row.stream == stream) {
            text.push_str(&event.text);
            text.push('\n');
        }
        let projected = excerpt(&text)?;
        let lines = projected
            .lines
            .iter()
            .map(|s| lasso_operator_logs::redact_line(s, root, Some(workspace)).0)
            .collect::<Vec<_>>();
        logs.push(
            json!({"type":kind,"path":null,"totalLines":projected.total_lines,"lines":lines}),
        );
    }
    Ok(json!(logs))
}
fn service(rt: &mut Runtime, id: &str, dependents: &[String]) -> Result<V> {
    let state = rt.dispatch(Request {
        action: "status".into(),
        service_id: Some(id.into()),
        generation: None,
        offline: false,
    })?;
    let logs = output(rt, id)?;
    let deps = rt
        .inventory
        .graph
        .dependencies(id)
        .map_err(anyhow::Error::msg)?;
    let m = &rt.inventory.services[id];
    let keys = |field: &str| {
        let mut names = m[field]
            .as_object()
            .into_iter()
            .flat_map(|v| v.keys())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    let field = |key: &str| -> Result<V> {
        let v = &m[key];
        if let Some(text) = v.as_str() {
            for path in [rt.workspace_root(), rt.inventory.root.as_path()] {
                if text.contains(path.to_str().context("non-UTF8 root")?) {
                    return Ok(V::Null);
                }
            }
            return redact(v);
        }
        Ok(V::Null)
    };
    let mut ports = json!({});
    if let Some(map) = m["ports"].as_object() {
        for (key, value) in map {
            if !key.is_empty()
                && key.len() <= 128
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                && value.as_u64().is_some_and(|port| port <= 65535)
            {
                ports[key] = value.clone();
            }
        }
    }
    let manifest = json!({"id":id,"name":field("name")?,"description":field("description")?,
        "version":field("version")?,"role":field("role")?,"ports":ports,"dependents":dependents,
        "enabled":m["enabled"]!=false,"dependencies":deps,
        "envKeys":keys("env"),"globalenvKeys":keys("globalenv"),"urlKeys":keys("urls")});
    let recovery = rt.recovery_history(id);
    let recovery = recovery.as_array().map(|rows| {
        rows.iter()
            .map(|r| json!({"at":r["at"],"kind":r["kind"],"ok":r["ok"]}))
            .collect::<Vec<_>>()
    });
    Ok(
        json!({"serviceId":id,"manifest":manifest,"lifecycle":{"installed":state["installed"],"configured":state["configured"],"running":state["running"],"runtime":{"pid":state["pid"],"exitCode":state["exitCode"]}},
 "healthy":state["healthy"],"updates":rt.observed_update(id),"recovery":recovery,"logs":logs}),
    )
}

// Keep every selected source alive through the final release check. A
// partial scope would undercount affected services and hide failures.
fn histories(rt: &Runtime, ids: &[String]) -> Option<(Vec<lasso_state::HealthSource>, V)> {
    use lasso_native::health_regression;
    if ids.is_empty() {
        return None;
    }
    let mut held = Vec::new();
    for id in ids {
        held.push(
            lasso_state::HealthSource::capture(
                &rt.inventory.root,
                id,
                rt.inventory.services.get(id)?,
            )
            .ok()??,
        );
    }
    let mut rows = Vec::new();
    for (id, source) in ids.iter().zip(&held) {
        rows.push(health_regression::service(id, source.verified_bytes().ok()?).ok()?);
    }
    let summary = health_regression::summarize(rows).ok()?;
    Some((held, serde_json::to_value(summary).ok()?))
}

fn with_history(base: &V, summary: V) -> Option<V> {
    let mut candidate = base.clone();
    let rows = summary["services"].as_array()?;
    for row in candidate["services"].as_array_mut()? {
        row["healthRegression"] = rows
            .iter()
            .find(|s| s["serviceId"] == row["serviceId"])?
            .clone();
    }
    candidate["healthRegression"] = summary;
    candidate["unavailable"]
        .as_array_mut()?
        .retain(|v| v != "healthRegression");
    (serde_json::to_vec(&candidate).ok()?.len() <= 256 * 1024).then_some(candidate)
}

pub(super) fn respond(rt: &mut Runtime, q: &Query, d: &Decision, target: &str) -> Result<(u16, V)> {
    let expected = lasso_api::bundle_policy(q);
    ensure!(
        d.effect.is_none() && d.status == expected.status && d.result == expected.result,
        "worker policy"
    );
    if expected.status != 200 {
        return Ok((expected.status, expected.result));
    }
    let invalid = || Ok((400, json!({"error":"invalid_request"})));
    let selected = if let Some((path, raw)) = target.split_once('?') {
        if path != lasso_api::BUNDLE || raw.contains('&') || !raw.starts_with("serviceId=") {
            return invalid();
        }
        let Some((_, id)) = form_urlencoded::parse(raw.as_bytes()).next() else {
            return invalid();
        };
        if id.is_empty()
            || id.len() > 256
            || id.contains(['/', '\\', '\0', '%', '�'])
            || matches!(id.as_ref(), "." | "..")
        {
            return invalid();
        }
        if !rt.inventory.services.contains_key(id.as_ref()) {
            return Ok((404, json!({"error":"unknown_service"})));
        }
        Some(id.into_owned())
    } else if target == lasso_api::BUNDLE {
        None
    } else {
        return invalid();
    };
    let ids = match &selected {
        Some(id) => vec![id.clone()],
        None => rt.inventory.services.keys().cloned().collect(),
    };
    if ids.len() > 64 {
        return Ok((413, json!({"error":"projection_limit"})));
    }
    let mut reverse = std::collections::BTreeMap::<String, Vec<String>>::new();
    for edge in rt.inventory.graph.edges().map_err(anyhow::Error::msg)? {
        reverse
            .entry(edge["from"].as_str().context("source")?.into())
            .or_default()
            .push(edge["to"].as_str().context("target")?.into());
    }
    let mut services = Vec::new();
    let mut size = 0;
    for id in &ids {
        let mut dependents = reverse.remove(id).unwrap_or_default();
        dependents.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let row = service(rt, id, &dependents)?;
        size += serde_json::to_vec(&row)?.len();
        if size > 240 * 1024 {
            return Ok((413, json!({"error":"projection_limit"})));
        }
        services.push(row);
    }
    let result = json!({"bundleVersion":1,"profile":"native-current","generatedAt":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
 "scope":{"kind":if selected.is_some(){"service"}else{"baseline"},"serviceId":selected},
 "runtime":{"serviceCount":services.len()},"services":services,
 "unavailable":["legacyPaths","archivedLogs","healthRegression"],
 "redaction":{"value":"[REDACTED]","rules":["environment names only","current streams only","private fields omitted"]}});
    ensure!(
        serde_json::to_vec(&result)?.len() <= 256 * 1024,
        "bundle limit"
    );
    let previous = stopped::capture(rt, &ids);
    let measured = histories(rt, &ids)
        .and_then(|(held, summary)| Some((held, with_history(&result, summary)?)));
    let correlation = format!(
        "{:x}",
        Sha256::digest(format!("diagnostics.completed:{}", q.request_id))
    );
    rt.observe_inbox_fact(q.revision, &correlation, Fact::DiagnosticsCompleted)?;
    if let Some((held, candidate)) = measured
        && held.iter().all(|source| source.verified_bytes().is_ok())
    {
        return Ok((200, stopped::apply(candidate, previous)?));
    }
    Ok((200, stopped::apply(result, previous)?))
}
