//! Native runtime operator contracts. The supervisor supplies the bounded source.
use crate::{Query, Role};
use anyhow::{Result, ensure};
use lasso_native::runtime::{Runtime, RuntimeAction};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
pub const ACTIONS: [&str; 4] = [
    "runtime_start_all",
    "runtime_stop_all",
    "runtime_reload",
    "runtime_set_autostart",
];
pub fn digest(value: &V) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))
}
pub fn actor_binding(binding: &str, actor: &[u8; 32]) -> String {
    format!("slrc_{}", digest(&json!(["fleet", binding, actor])))
}
pub fn native_action(action: &str, autostart: bool) -> Option<RuntimeAction> {
    Some(match action {
        "runtime_start_all" => RuntimeAction::StartAll,
        "runtime_stop_all" => RuntimeAction::StopAll,
        "runtime_reload" => RuntimeAction::Reload,
        "runtime_set_autostart" => RuntimeAction::SetAutostart(autostart),
        _ => return None,
    })
}
pub fn internal_id(action: &str, autostart: bool) -> &'static str {
    if action == "runtime_set_autostart" {
        if autostart {
            "startup-on"
        } else {
            "startup-off"
        }
    } else {
        "runtime"
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Availability(bool),
    Preview,
    Execute,
    Recovery(String, BTreeMap<String, String>),
}
fn service(raw: &str) -> Option<String> {
    let mut input = raw.bytes();
    let mut out = Vec::new();
    while let Some(c) = input.next() {
        out.push(if c == b'%' {
            let a = char::from(input.next()?).to_digit(16)?;
            let b = char::from(input.next()?).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            c
        });
    }
    let id = String::from_utf8(out).ok()?;
    lasso_native::manifest::part(&id).ok()?;
    Some(id)
}
pub fn route(q: &Query) -> Option<Result<Route, &'static str>> {
    let (path, raw) = q.target.split_once('?').unwrap_or((&q.target, ""));
    let runtime = path.starts_with("/api/operator/v2/runtime/");
    let recovery = path
        .strip_prefix("/api/operator/v2/services/")
        .and_then(|tail| tail.strip_suffix("/recovery"));
    if !runtime && recovery.is_none() {
        return None;
    }
    Some((|| {
        let mut args = BTreeMap::new();
        for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
            if args.insert(key.into_owned(), value.into_owned()).is_some() {
                return Err("invalid_request");
            }
        }
        match (q.method.as_str(), path) {
            ("GET", "/api/operator/v2/runtime/availability") => {
                if args.len() > 1
                    || args.keys().any(|k| k != "actions")
                    || args.get("actions").is_some_and(|v| v != "extended")
                {
                    return Err("invalid_request");
                }
                Ok(Route::Availability(args.contains_key("actions")))
            }
            ("POST", "/api/operator/v2/runtime/preview") if args.is_empty() => Ok(Route::Preview),
            ("POST", "/api/operator/v2/runtime/execute") if args.is_empty() => Ok(Route::Execute),
            ("GET", _) if recovery.is_some() => {
                if args
                    .keys()
                    .any(|k| !matches!(k.as_str(), "limit" | "cursor"))
                {
                    return Err("invalid_request");
                }
                Ok(Route::Recovery(
                    service(recovery.unwrap()).ok_or("invalid_request")?,
                    args,
                ))
            }
            _ => Err("invalid_request"),
        }
    })())
}
pub fn body(value: &V, execute: bool) -> Result<&str, &'static str> {
    let object = value.as_object().ok_or("invalid_request")?;
    let action = value["actionId"]
        .as_str()
        .filter(|s| ACTIONS.contains(s))
        .ok_or("invalid_request")?;
    let keys = if execute {
        vec![
            "actionId",
            "planId",
            "expectedRevision",
            "idempotencyKey",
            "confirmationId",
            "confirmationResponse",
        ]
    } else if action == "runtime_set_autostart" {
        vec!["actionId", "expectedRevision", "autostart"]
    } else {
        vec!["actionId", "expectedRevision"]
    };
    if object.len() != keys.len() || object.keys().any(|key| !keys.contains(&key.as_str())) {
        return Err("invalid_request");
    }
    for key in keys {
        if key == "autostart" {
            if !value[key].is_boolean() {
                return Err("invalid_request");
            }
        } else if !value[key]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 200)
        {
            return Err("invalid_request");
        }
    }
    Ok(action)
}
pub fn request_shape(value: &V, execute: bool) -> V {
    match body(value, execute) {
        Ok(action) => json!({"valid":true,"actionId":action}),
        Err(_) => json!({"valid":false}),
    }
}
pub fn available() -> V {
    json!({"supported":true,"available":true,"reasonCode":null})
}
pub fn unavailable(reason: &str) -> V {
    json!({"supported":true,"available":false,"reasonCode":reason})
}
pub fn envelope(q: &Query, data: V) -> V {
    json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,"generatedAt":q.body["fleetSource"]["at"],"data":data})
}
/// Read-only native preflight. Never serialize declarations or their errors.
pub fn runtime_source(rt: &Runtime, q: &Query) -> Result<V> {
    let startup = rt.autostart_enabled()?;
    let mut plans = serde_json::Map::new();
    for action in ACTIONS {
        let preflight = rt.runtime_targets(native_action(action, true).unwrap());
        let (availability, targets) = match preflight {
            Ok(targets) if targets.len() > 256 => (unavailable("dependency_blocked"), vec![]),
            Ok(targets)
                if targets.is_empty()
                    && matches!(
                        action,
                        "runtime_start_all" | "runtime_stop_all" | "runtime_reload"
                    ) =>
            {
                (unavailable("no_mutation_required"), targets)
            }
            Ok(targets) => (available(), targets),
            Err(_) => (unavailable("dependency_blocked"), vec![]),
        };
        plans.insert(
            action.into(),
            json!({"availability":availability,"targets":targets}),
        );
    }
    let generation = rt.revision().to_string();
    let epoch = q.epoch.to_string();
    let revision = format!(
        "runtime-{}",
        digest(&json!([q.digest, generation, epoch, startup, plans]))
    );
    Ok(
        json!({"runtimeRevision":revision,"generation":generation,"modelEpoch":epoch,"startup":{"autostart":startup},"plans":plans}),
    )
}
pub fn runtime_availability(source: &V, extended: bool, role: Role) -> Result<V> {
    let revision = source["runtimeRevision"]
        .as_str()
        .filter(|s| s.starts_with("runtime-") && s.len() == 72)
        .ok_or_else(|| anyhow::anyhow!("fleet source unavailable"))?;
    ensure!(
        source["generation"].is_string()
            && source["modelEpoch"].is_string()
            && source["startup"]["autostart"].is_boolean(),
        "fleet source unavailable"
    );
    let mut caps = vec![];
    let mut bindings = vec![];
    for action in ACTIONS.into_iter().take(if extended { 4 } else { 2 }) {
        let state = if role == Role::Admin {
            source["plans"][action]["availability"].clone()
        } else {
            unavailable("permission_denied")
        };
        ensure!(
            state["supported"] == true
                && state["available"].is_boolean()
                && (state["available"] == true) == state["reasonCode"].is_null()
                && (state["available"] == true
                    || state["reasonCode"].as_str().is_some_and(|s| [
                        "no_mutation_required",
                        "dependency_blocked",
                        "source_unavailable",
                        "permission_denied"
                    ]
                    .contains(&s))),
            "fleet preflight unavailable"
        );
        let (profile, scope) = match action {
            "runtime_start_all" | "runtime_stop_all" => {
                ("administrator", "service-lasso:runtime:admin")
            }
            "runtime_reload" => ("operator", "service-lasso:lifecycle:write"),
            _ => ("maintainer", "service-lasso:config:write"),
        };
        caps.push(json!({"id":action,"availability":state,"requiredProfile":profile,"requiredScopes":["service-lasso:read",scope],"confirmationPolicy":"required","bindingRequirements":["graph_revision","definition_revision","runtime_generation","model_epoch","allocation_revision","artifact_revision"]}));
        bindings.push(json!({"actionId":action,"availability":state,"expectedRevision":(state["available"]==true).then_some(revision)}));
    }
    let mut data = json!({"runtimeRevision":revision,"generation":source["generation"],"modelEpoch":source["modelEpoch"],"capabilities":caps,"mutationBindings":bindings,"availability":available()});
    if extended {
        data["startup"] = source["startup"].clone();
    }
    Ok(data)
}
pub fn preview(native: &V, revision: &str, action: &str, autostart: bool) -> V {
    let mut targets = native["targets"].as_array().cloned().unwrap_or_default();
    if action == "runtime_reload" {
        targets.reverse();
    }
    let effect = match action {
        "runtime_start_all" => "start_runtime",
        "runtime_stop_all" => "stop_runtime",
        "runtime_reload" => "reload_runtime",
        _ => {
            if autostart {
                "enable_autostart"
            } else {
                "disable_autostart"
            }
        }
    };
    json!({"scope":"runtime","actionId":action,"planId":native["planId"],"expectedRevision":revision,"generation":native["generation"],"modelEpoch":native["modelEpoch"],"targets":targets,"effects":[effect],"availability":available(),"confirmation":native["confirmation"],"expiresAt":native["expiresAt"]})
}
pub fn operation(native: &V, targets: &[String]) -> Result<V> {
    ensure!(
        native["actionId"]
            .as_str()
            .is_some_and(|s| ACTIONS.contains(&s)),
        "not a fleet operation"
    );
    let mut targets = targets.to_vec();
    if native["actionId"] == "runtime_reload" {
        targets.reverse();
    }
    let mut result = json!({"scope":"runtime","targets":targets});
    for key in [
        "operationId",
        "actionId",
        "status",
        "phase",
        "outcome",
        "correlationId",
        "createdAt",
        "updatedAt",
        "expiresAt",
        "cancellationSupported",
    ] {
        result[key] = native
            .get(key)
            .ok_or_else(|| anyhow::anyhow!("fleet operation unavailable"))?
            .clone();
    }
    if native["actionId"] == "runtime_reload"
        && targets.is_empty()
        && native["status"] == "succeeded"
    {
        result["status"] = json!("skipped");
        result["phase"] = json!("skipped");
        result["outcome"] = json!("skipped");
    }
    Ok(result)
}

/// Validate only native recovery metadata. Raw messages/commands are never copied.
pub fn recovery_rows(source: &V) -> Result<(Vec<V>, bool)> {
    let source = source
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("recovery unavailable"))?;
    ensure!(source.len() <= 1000, "recovery source limit");
    let mut rows = vec![];
    for row in source.iter().take(100) {
        let kind = row["kind"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("recovery kind unavailable"))?;
        ensure!(
            matches!(kind, "monitor" | "restart" | "doctor" | "hook"),
            "recovery kind unavailable"
        );
        let at = row["at"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("recovery timestamp unavailable"))?;
        chrono::DateTime::parse_from_rfc3339(at)?;
        let steps = matches!(kind, "doctor" | "hook");
        let count = if steps {
            row["stepSummary"]["total"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("recovery count unavailable"))?
        } else {
            0
        };
        let failed = if steps {
            row["stepSummary"]["failed"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("recovery count unavailable"))?
        } else {
            0
        };
        ensure!(count <= 100 && failed <= count, "invalid recovery counts");
        let blocked = if steps {
            row["blocked"]
                .as_bool()
                .ok_or_else(|| anyhow::anyhow!("recovery flag unavailable"))?
        } else {
            false
        };
        let status = if kind == "monitor" {
            "observed"
        } else if row["ok"] == true {
            "succeeded"
        } else {
            ensure!(row["ok"] == false, "recovery result unavailable");
            "failed"
        };
        let phase = if kind == "hook" {
            Some(
                row["phase"]
                    .as_str()
                    .filter(|s| {
                        [
                            "preRestart",
                            "postRestart",
                            "preUpgrade",
                            "postUpgrade",
                            "rollback",
                            "onFailure",
                        ]
                        .contains(s)
                    })
                    .unwrap_or("hook"),
            )
        } else {
            None
        };
        rows.push(json!({"kind":kind,"at":chrono::DateTime::parse_from_rfc3339(at)?.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"status":status,"phase":phase,"stepCount":count,"failedSteps":failed,"blocked":blocked}));
    }
    Ok((rows, source.len() > 100))
}

struct Snapshot {
    rows: Vec<V>,
    binding: String,
    expires: i64,
    truncated: bool,
}
#[derive(Default)]
pub struct Pages {
    snapshots: BTreeMap<String, Snapshot>,
}

/// Build only the fixed public source; declarations and raw errors stay native.
pub fn capture(rt: &Runtime, q: &Query, pages: &mut Pages, actor: &[u8; 32]) -> V {
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut source = json!({"at":at});
    if !matches!(q.role, Role::Admin | Role::Observer) {
        return source;
    }
    match route(q) {
        Some(Ok(Route::Recovery(id, args))) if q.role == Role::Admin => {
            let Some(manifest) = rt.inventory.services.get(&id) else {
                source["error"] = json!("unknown_service");
                return source;
            };
            let rows = recovery_rows(&rt.recovery_history(&id));
            let Ok((rows, truncated)) = rows else {
                source["error"] = json!("source_unavailable");
                return source;
            };
            let binding = digest(&json!([
                actor_binding(&q.binding, actor),
                id,
                q.digest,
                q.epoch
            ]));
            let page = pages.page(rows, truncated, &binding, &args);
            let page = match page {
                Ok(page) => page,
                Err(error) => {
                    source["error"] = json!(error);
                    return source;
                }
            };
            let configured = manifest.get("doctor").is_some_and(|d| {
                d["enabled"] == true && d["steps"].as_array().is_some_and(|a| !a.is_empty())
            });
            let doctor_available = configured && rt.doctor_binding(&id).is_ok();
            let availability = if doctor_available {
                available()
            } else {
                unavailable(if configured {
                    "source_unavailable"
                } else {
                    "not_configured"
                })
            };
            source["recovery"] = json!({"serviceId":id,"definitionRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"doctor":{"id":"service_recovery_doctor","availability":availability,"requiredProfile":"operator","requiredScopes":["service-lasso:read","service-lasso:logs:read","service-lasso:lifecycle:write"],"confirmationPolicy":"required","bindingRequirements":["definition_revision","runtime_generation","artifact_revision"],"expectedRevision":if doctor_available { Some(&q.digest) } else { None }},"history":page});
        }
        Some(Ok(Route::Availability(_) | Route::Preview | Route::Execute)) => {
            match runtime_source(rt, q) {
                Ok(value) => source["runtime"] = value,
                Err(_) => source["error"] = json!("source_unavailable"),
            }
        }
        _ => (),
    }
    source
}
pub fn decide(q: &Query) -> Option<crate::Decision> {
    let route = route(q)?;
    Some((|| {
        if q.role == Role::Anonymous {
            return q.reject(401, "authentication_required");
        }
        let route = match route {
            Ok(route) => route,
            Err(error) => return q.reject(400, error),
        };
        if !matches!(q.role, Role::Admin | Role::Observer)
            || (q.role != Role::Admin && !matches!(route, Route::Availability(_)))
        {
            return q.reject(403, "permission_denied");
        }
        let source = &q.body["fleetSource"];
        if let Some(error) = source["error"].as_str() {
            return q.reject(
                match error {
                    "unknown_service" => 404,
                    "invalid_request" => 400,
                    "binding_stale" => 409,
                    _ => 503,
                },
                error,
            );
        }
        if !source["at"]
            .as_str()
            .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
        {
            return q.reject(503, "source_unavailable");
        }
        match route {
            Route::Availability(extended) => {
                match runtime_availability(&source["runtime"], extended, q.role) {
                    Ok(data) => q.response(200, envelope(q, data)),
                    Err(_) => q.reject(503, "source_unavailable"),
                }
            }
            Route::Recovery(_, _) => {
                if source["recovery"].is_object() {
                    q.response(200, envelope(q, source["recovery"].clone()))
                } else {
                    q.reject(503, "source_unavailable")
                }
            }
            Route::Preview | Route::Execute => {
                let executing = matches!(route, Route::Execute);
                let shape = &q.body["requestShape"];
                if shape["valid"] != true
                    || !shape["actionId"]
                        .as_str()
                        .is_some_and(|s| ACTIONS.contains(&s))
                {
                    return q.reject(400, "invalid_request");
                }
                q.response(
                    200,
                    json!({"fleetRoute":if executing{"execute"}else{"preview"}}),
                )
            }
        }
    })())
}
impl Pages {
    pub fn page(
        &mut self,
        rows: Vec<V>,
        truncated: bool,
        binding: &str,
        args: &BTreeMap<String, String>,
    ) -> Result<V, &'static str> {
        let limit = match args.get("limit") {
            None => 25,
            Some(s) => s
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=25).contains(n))
                .ok_or("invalid_request")?,
        };
        let now = chrono::Utc::now().timestamp_millis();
        self.snapshots.retain(|_, s| s.expires > now);
        let (mut revision, offset) = if let Some(cursor) = args.get("cursor") {
            let parts: Vec<_> = cursor.split(':').collect();
            if parts.len() != 3 {
                return Err("invalid_request");
            }
            let revision = format!("projection-{}", parts[0]);
            let offset = parts[1].parse::<usize>().map_err(|_| "invalid_request")?;
            let expiry = parts[2].parse::<i64>().map_err(|_| "invalid_request")?;
            let snapshot = self.snapshots.get(&revision).ok_or("binding_stale")?;
            if snapshot.binding != binding || snapshot.expires != expiry {
                return Err("binding_stale");
            }
            (revision, offset)
        } else {
            let revision = format!("projection-{}", digest(&json!([rows, binding, truncated])));
            if !self.snapshots.contains_key(&revision) {
                if self.snapshots.len() >= 128 {
                    return Err("source_unavailable");
                }
                self.snapshots.insert(
                    revision.clone(),
                    Snapshot {
                        rows,
                        binding: binding.into(),
                        expires: now + 60000,
                        truncated,
                    },
                );
            }
            (revision, 0)
        };
        let snapshot = self.snapshots.get(&revision).ok_or("binding_stale")?;
        if offset > snapshot.rows.len() {
            return Err("invalid_request");
        }
        let end = offset.saturating_add(limit).min(snapshot.rows.len());
        let suffix = revision.split_off(11);
        Ok(
            json!({"snapshotId":format!("projection-{suffix}"),"sourceRevision":format!("projection-{suffix}"),"rows":snapshot.rows[offset..end],"nextCursor":(end<snapshot.rows.len()).then(||format!("{suffix}:{end}:{}",snapshot.expires)),"expiresAt":chrono::DateTime::from_timestamp_millis(snapshot.expires).ok_or("source_unavailable")?.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"truncated":snapshot.truncated}),
        )
    }
}
