use super::{Digest, Query, Request, Result, Runtime, Sha256, V, ensure, json};
use anyhow::Context;
use chrono::{SecondsFormat, TimeDelta, Utc};
use lasso_api::operator::{availability, available};
use lasso_native::runtime::RuntimeAction;
#[path = "fleet_operations.rs"]
mod fleet_operations;
fn runtime_action(action: &str, id: &str) -> Option<RuntimeAction> {
    match (action, id) {
        ("runtime_start_all", "runtime") => Some(RuntimeAction::StartAll),
        ("runtime_stop_all", "runtime") => Some(RuntimeAction::StopAll),
        ("runtime_reload", "runtime") => Some(RuntimeAction::Reload),
        ("runtime_set_autostart", "startup-on") => Some(RuntimeAction::SetAutostart(true)),
        ("runtime_set_autostart", "startup-off") => Some(RuntimeAction::SetAutostart(false)),
        _ => None,
    }
}
use lasso_native::runtime::ReleaseAction;
fn release_action(action: &str) -> Option<ReleaseAction> {
    match action {
        "update_check" => Some(ReleaseAction::Check),
        "update_download" => Some(ReleaseAction::Download),
        "update_install" => Some(ReleaseAction::Install),
        _ => None,
    }
}
fn verb(action: &str) -> Option<&str> {
    if action == "setup_step_run" {
        return Some(action);
    }
    if release_action(action).is_some() {
        return Some(action);
    }
    if matches!(
        action,
        "runtime_start_all" | "runtime_stop_all" | "runtime_reload" | "runtime_set_autostart"
    ) {
        return Some(action);
    }
    if action == "service_install" {
        Some("install")
    } else {
        lasso_api::operator::verb(action)
    }
}
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
#[path = "guarded.rs"]
mod guarded;
#[path = "history_restore.rs"]
mod history_restore;
#[path = "logs.rs"]
mod logs;
#[path = "operator_broker.rs"]
mod operator_broker;
#[path = "operator_catalog.rs"]
mod operator_catalog;
#[path = "operator_config.rs"]
mod operator_config;
#[path = "operator_mcp.rs"]
mod operator_mcp;
#[path = "operator_network.rs"]
mod operator_network;
#[path = "operator_pages.rs"]
mod operator_pages;
#[path = "operator_registration.rs"]
mod operator_registration;
#[path = "operator_routes.rs"]
mod operator_routes;
#[path = "operator_security.rs"]
mod operator_security;
#[path = "operator_updates.rs"]
mod operator_updates;
#[path = "removal.rs"]
mod removal;
#[path = "selected_actions.rs"]
mod selected_actions;
use selected_actions::service_reload;
type Reply = (u16, V);
fn stamp(seconds: i64) -> String {
    (Utc::now() + TimeDelta::seconds(seconds)).to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn reject(code: u16, name: &str) -> Reply {
    (code, json!({"error":name,"code":name}))
}
pub(super) fn envelope(q: &Query, mut data: V) -> Reply {
    // Operator v2 represents the cancellable queue as a preflight phase.
    // Keep the existing MCP and persisted journal grammar unchanged.
    if q.role == lasso_api::Role::Admin
        && data["operation"]["status"] == "queued"
        && data["operation"]["phase"] == "queued"
    {
        data["operation"]["phase"] = json!("preflight");
    }
    (
        200,
        json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,"generatedAt":stamp(0),"data":data}),
    )
}
fn nonce() -> Result<String> {
    let mut b = [0; 16];
    getrandom::fill(&mut b).map_err(|_| anyhow::anyhow!("entropy"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(b)))
}
struct Reservation {
    key: String,
    query: Query,
    dispatch_at: Instant,
}
#[path = "queue_pages.rs"]
mod queue_pages;
struct Plan {
    command: Option<(String, String)>,
    queue: Option<queue_pages::Intent>,
    patch: Option<operator_config::Patch>,
    force: bool,
    setup: Option<(String, String)>,
    deadline: Instant,
    binding: String,
    revision: u64,
    epoch: u64,
    preview: V,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Flags {
    #[serde(rename = "serviceId")]
    id: String,
    installed: bool,
    configured: bool,
    running: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queue: Option<queue_pages::Receipt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flags: Vec<Flags>,
    binding: String,
    fingerprint: String,
    // Public operations address only the requested service, as required
    // by the v2 contract. Preserve the full preview for owner audit.
    confirmed_targets: Vec<String>,
    operation: V,
}
fn hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|c| c.is_ascii_hexdigit())
}
impl Record {
    fn valid(&self) -> bool {
        let v = &self.operation;
        let service = v["serviceId"].as_str().unwrap_or_default();
        let state = match v["status"].as_str() {
            Some("queued") => v["phase"] == "queued" && v["outcome"].is_null() && cancellable(v),
            Some("cancelled") => {
                v["phase"] == "cancelled"
                    && v["outcome"] == "cancelled"
                    && (cancellable(v)
                        || matches!(
                            v["actionId"].as_str(),
                            Some("declared_action_run" | "setup_step_run" | "service_reload")
                        ))
            }
            Some("running") => v["phase"] == "preflight" && v["outcome"].is_null(),
            Some("succeeded") => v["phase"] == "completed" && v["outcome"] == "succeeded",
            Some("failed" | "unknown_after_crash") => {
                v["phase"] == v["status"] && v["outcome"] == v["status"]
            }
            _ => false,
        };
        v.as_object()
            .is_some_and(|o| o.len() == 12 && o.contains_key("outcome"))
            && state
            && match &self.queue {
                Some(receipt) => v["actionId"] == "queue_plan_execute" && receipt.valid(),
                None => v["actionId"] != "queue_plan_execute",
            }
            && v["cancellationSupported"]
                == (v["status"] == "queued"
                    || (v["status"] == "running"
                        && (v["actionId"] == "declared_action_run"
                            || v["actionId"] == "setup_step_run"
                                && v["cancellationSupported"] == true)))
            && self
                .binding
                .strip_prefix("slrc_")
                .is_some_and(|h| hex(h, 64))
            && hex(&self.fingerprint, 64)
            && v["operationId"]
                .as_str()
                .and_then(|s| {
                    s.strip_prefix(if v["actionId"] == "queue_plan_execute" {
                        "queue-operation-"
                    } else {
                        "mcp-operation-"
                    })
                })
                .is_some_and(|s| hex(s, 32))
            && v["correlationId"].as_str().is_some_and(|s| hex(s, 32))
            && (v["actionId"] == removal::ACTION
                || v["actionId"] == "config_patch"
                || service_reload::command(&v["actionId"])
                || v["actionId"] == "queue_plan_execute"
                || v["actionId"].as_str().and_then(verb).is_some())
            && !service.is_empty()
            && service.len() <= 256
            && service
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
            && v["targets"] == json!([service])
            && self.confirmed_targets.len() <= 256
            && (if v["status"] == "succeeded"
                && v["actionId"].as_str().is_some_and(|a| {
                    runtime_action(a, service).is_some()
                        || release_action(a).is_some()
                        || a == "setup_step_run"
                }) {
                self.flags
                    .iter()
                    .map(|f| &f.id)
                    .eq(self.confirmed_targets.iter())
            } else {
                self.flags.is_empty()
            })
            && match v["actionId"].as_str() {
                Some(a) if a.starts_with("runtime_") => {
                    runtime_action(a, service).is_some_and(|act| {
                        !matches!(act, RuntimeAction::SetAutostart(_))
                            || self.confirmed_targets.is_empty()
                    })
                }
                Some("service_stop") => {
                    self.confirmed_targets.first().is_some_and(|s| s == service)
                }
                Some("service_start" | "service_restart") => {
                    self.confirmed_targets.last().is_some_and(|s| s == service)
                }
                _ => self.confirmed_targets == [service],
            }
            && self
                .confirmed_targets
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == self.confirmed_targets.len()
            && self.confirmed_targets.iter().all(|id| {
                !id.is_empty()
                    && id.len() <= 256
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
            })
            && ["createdAt", "updatedAt", "expiresAt"].iter().all(|k| {
                v[k].as_str()
                    .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
            })
    }
}
fn cancellable(v: &V) -> bool {
    matches!(
        v["actionId"].as_str(),
        Some("update_check" | "update_download")
    )
}
pub struct Operations {
    setup_run: Option<(String, u64)>,
    catalog_plans: BTreeMap<String, operator_catalog::Plan>,
    registrations: BTreeMap<String, operator_registration::Prepared>,
    pages: operator_pages::Pages,
    queue_pages: queue_pages::Pages,
    reserved: Option<Reservation>,
    plans: BTreeMap<String, Plan>,
    records: BTreeMap<String, Record>,
}
impl Operations {
    pub fn effects_pending(&self) -> bool {
        self.reserved.is_some()
            || self.records.values().any(|r| {
                matches!(
                    r.operation["status"].as_str(),
                    Some("queued" | "running" | "unknown_after_crash")
                )
            })
    }
    /// Disposable composition wiring; retained separately from producer delivery.
    pub fn metadata(
        &mut self,
        q: &Query,
        profiles: &[lasso_api::Role],
        action: &str,
    ) -> Result<Reply> {
        let admitted = matches!(q.role, lasso_api::Role::Admin | lasso_api::Role::Observer);
        let security = if admitted {
            operator_security::Source::PreProvisionedToken(q.role)
        } else {
            operator_security::Source::Unavailable
        };
        let mcp = if admitted {
            operator_mcp::Source::PreProvisioned {
                profiles,
                durable_operations: true,
            }
        } else {
            operator_mcp::Source::Unavailable
        };
        if !admitted {
            return Ok(reject(403, "permission_denied"));
        }
        match action {
            "security" => self.pages.page(q, || operator_security::rows(security)),
            "mcp" => self.pages.page(q, || operator_mcp::rows(mcp)),
            _ => Ok(reject(404, "not_found")),
        }
    }
    pub fn load(rt: &Runtime) -> Result<Self> {
        Self::decode(rt.operations()?)
    }
    pub fn inspect_settled(doc: Option<V>) -> Result<()> {
        let ops = Self::decode(doc)?;
        ensure!(
            ops.records.values().all(|r| matches!(
                r.operation["status"].as_str(),
                Some("succeeded" | "failed" | "cancelled")
            )),
            "unsettled operation"
        );
        Ok(())
    }
    fn decode(doc: Option<V>) -> Result<Self> {
        let ops = Self {
            setup_run: None,
            catalog_plans: BTreeMap::new(),
            registrations: BTreeMap::new(),
            pages: Default::default(),
            queue_pages: queue_pages::Pages::new()?,
            reserved: None,
            plans: BTreeMap::new(),
            records: serde_json::from_value(doc.unwrap_or(json!({})))
                .map_err(|_| anyhow::anyhow!("invalid operator ledger"))?,
        };
        ensure!(
            ops.records.len() <= 128 && ops.records.iter().all(|(k, r)| hex(k, 64) && r.valid()),
            "invalid operator ledger"
        );
        Ok(ops)
    }
    pub fn open(rt: &mut Runtime) -> Result<Self> {
        let mut ops = Self::load(rt)?;
        // Never reissue an ambiguous invocation after loss of the supervisor.
        let mut changed = false;
        for r in ops.records.values_mut() {
            if r.operation["status"] == "queued" {
                finish(&mut r.operation, "cancelled");
                changed = true;
            } else if r.operation["status"] == "running" {
                finish(&mut r.operation, "unknown_after_crash");
                changed = true;
            }
        }
        if changed {
            ops.save(rt)?;
        }
        ops.retire(rt)?;
        Ok(ops)
    }
    pub fn dispatch_due(
        &mut self,
        rt: &mut Runtime,
        epoch: u64,
        mut authorize: impl FnMut(&Query) -> bool,
    ) -> Result<()> {
        let Some(r) = self.reserved.as_ref() else {
            return Ok(());
        };
        if Instant::now() < r.dispatch_at {
            return Ok(());
        }
        let Reservation { key, query: q, .. } = self.reserved.take().unwrap();
        let rec = &self.records[&key];
        let op = &rec.operation;
        ensure!(
            op["status"] == "queued" && cancellable(op),
            "invalid reservation"
        );
        let id = op["serviceId"].as_str().unwrap().to_owned();
        let action = release_action(op["actionId"].as_str().unwrap()).unwrap();
        let allowed = matches!(q.role, lasso_api::Role::Updates | lasso_api::Role::Admin)
            && q.binding == rec.binding
            && q.revision == rt.revision()
            && epoch == q.epoch
            && rt.inventory.digest == q.digest
            && op["expiresAt"]
                .as_str()
                .is_some_and(|end| end > stamp(0).as_str())
            && rt.release_plan(&id, action).is_ok()
            && rt.broker_effect_allowed().is_ok()
            && authorize(&q);
        let op = &mut self.records.get_mut(&key).unwrap().operation;
        if !allowed {
            finish(op, "cancelled");
            return self.save(rt);
        }
        op["status"] = json!("running");
        op["phase"] = json!("preflight");
        op["cancellationSupported"] = json!(false);
        op["updatedAt"] = json!(stamp(0));
        self.save(rt)?;
        let ok = rt.apply_release(rt.revision(), &id, action, false).is_ok();
        let rec = self.records.get_mut(&key).unwrap();
        if ok {
            let state = rt.dispatch(Request {
                action: "status".into(),
                service_id: Some(id.clone()),
                generation: None,
                offline: true,
            })?;
            rec.flags.push(Flags {
                id,
                installed: state["installed"] == true,
                configured: state["configured"] == true,
                running: state["running"] == true,
            });
        }
        finish(&mut rec.operation, if ok { "succeeded" } else { "failed" });
        self.save(rt)
    }
    pub fn retire(&mut self, rt: &mut Runtime) -> Result<()> {
        if rt.retire_expired_operations()? > 0 {
            self.records.retain(|k, _| !rt.retired_operation(k));
            self.plans.clear();
        }
        Ok(())
    }
    fn save(&self, rt: &mut Runtime) -> Result<()> {
        ensure!(
            self.records.values().all(Record::valid),
            "invalid operator record"
        );
        rt.commit_operations(rt.revision(), serde_json::to_value(&self.records)?)
    }
    pub fn handle(&mut self, rt: &mut Runtime, q: &Query, id: &str, action: &str) -> Result<Reply> {
        ensure!(rt.revision() == q.revision, "stale operation");
        self.plans.retain(|_, p| {
            p.deadline > Instant::now() && p.epoch == q.epoch && p.revision == q.revision
        });
        match action {
            "network" => self
                .pages
                .page(q, || operator_network::rows(rt, &q.services)),
            "routes" => self
                .pages
                .page(q, || operator_routes::rows(rt, &q.services)),
            "installed" => self.pages.page(q, || operator_pages::installed(rt, q)),
            "config-form" | "config-preview" => self.config_plan(rt, q, id, action),
            "logs" => Ok(logs::read(rt, q, id)),
            "lifecycle-availability" => Ok(envelope(q, operator_updates::lifecycle(rt, q, id))),
            "update-form" => Ok(envelope(q, operator_updates::form(rt, q, id))),
            "preview" => self.preview(rt, q, id),
            "execute" => self.execute(rt, q, id),
            "read" | "cancel" => {
                let Some(r) = self
                    .records
                    .values()
                    .find(|r| r.binding == q.binding && r.operation["operationId"] == id)
                else {
                    return Ok(reject(404, "operation_not_found"));
                };
                let op = &r.operation;
                if action == "cancel" && op["status"] == "queued" {
                    let Some(reservation) = self.reserved.as_ref() else {
                        return Ok(reject(409, "operation_busy"));
                    };
                    let record = self.records.get_mut(&reservation.key).unwrap();
                    ensure!(
                        record.binding == q.binding && record.operation["operationId"] == id,
                        "reservation mismatch"
                    );
                    finish(&mut record.operation, "cancelled");
                    let aid = record.operation["actionId"].clone();
                    self.save(rt)?;
                    self.reserved = None;
                    return Ok(envelope(
                        q,
                        json!({"operationId":id,"actionId":aid,"status":"requested"}),
                    ));
                }
                Ok(envelope(
                    q,
                    if action == "read" {
                        json!({"operation":op})
                    } else {
                        json!({"operationId":id,"actionId":op["actionId"],"status":"too_late"})
                    },
                ))
            }
            _ => Ok(reject(400, "invalid_request")),
        }
    }
    fn preview(&mut self, rt: &Runtime, q: &Query, id: &str) -> Result<Reply> {
        let b = &q.body;
        let Some(action) = b["actionId"].as_str().and_then(verb) else {
            return Ok(reject(400, "invalid_request"));
        };
        if q.role == lasso_api::Role::Admin
            && let Some(a) = release_action(action)
        {
            return self.public_update(rt, q, id, a);
        }
        let force = action == "update_install" && b["input"]["force"] == true;
        if !b.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "actionId" | "expectedRevision" | "definitionRevision" | "input"
                )
            }) && o.get("input").is_none_or(|v| {
                *v == json!({})
                    || (action == "update_install"
                        && q.role == lasso_api::Role::Updates
                        && v.as_object().is_some_and(|o| {
                            o.len() == 1 && o.get("force").is_some_and(V::is_boolean)
                        }))
            })
        }) {
            return Ok(reject(400, "invalid_request"));
        }
        if b["definitionRevision"] != q.digest || b["expectedRevision"] != q.digest {
            return Ok(reject(409, "revision_conflict"));
        }
        if action == "setup_step_run" && q.role != lasso_api::Role::Configuration {
            return Ok(reject(403, "permission_denied"));
        }
        if action == "install" && (q.role != lasso_api::Role::Configuration || !rt.can_install(id))
        {
            return Ok(reject(409, "dependency_blocked"));
        }
        if action == "configure" && !lasso_api::operator::can_configure(q, id) {
            return Ok(reject(409, "dependency_blocked"));
        }
        if self.plans.len() >= 64 {
            return Ok(reject(429, "preview_limit"));
        }
        let targets = if let Some(act) = release_action(action) {
            if q.role != lasso_api::Role::Updates {
                return Ok(reject(403, "permission_denied"));
            }
            if rt.release_plan_with_force(id, act, force).is_err() {
                return Ok(reject(409, "preflight_failed"));
            }
            vec![id.to_owned()]
        } else if action.starts_with("runtime_") {
            let allowed = match action {
                "runtime_start_all" | "runtime_stop_all" => q.role == lasso_api::Role::RuntimeAdmin,
                "runtime_reload" => q.role == lasso_api::Role::Lifecycle,
                "runtime_set_autostart" => q.role == lasso_api::Role::Configuration,
                _ => false,
            };
            if !allowed {
                return Ok(reject(403, "permission_denied"));
            }
            let Some(act) = runtime_action(action, id) else {
                return Ok(reject(400, "invalid_request"));
            };
            let Ok(targets) = rt.runtime_targets(act) else {
                return Ok(reject(409, "dependency_blocked"));
            };
            targets
        } else if action == "stop" {
            let Ok(targets) = rt.stop_targets(id) else {
                return Ok(reject(409, "dependency_blocked"));
            };
            targets
        } else if matches!(action, "start" | "restart") {
            let Ok(order) = rt.inventory.order(id) else {
                return Ok(reject(409, "dependency_blocked"));
            };
            order
        } else {
            vec![id.to_string()]
        };
        if targets.len() > 256 {
            return Ok(reject(409, "dependency_limit"));
        }
        let expires = stamp(120);
        let plan = nonce()?;
        // Execution verbs and MCP tool names are not public operator IDs.
        let public = b["actionId"].as_str().unwrap();
        let Some(effect) = lasso_api::operator::preview_effect(public, id) else {
            return Ok(reject(400, "invalid_request"));
        };
        let phrase = format!("confirm {} {}", public.replace('_', "-"), nonce()?);
        let preview = json!({"planId":plan,"serviceId":id,"actionId":b["actionId"],"definitionRevision":q.digest,"expectedRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":targets,"effects":[effect],"availability":available(),"confirmation":{"required":true,"id":nonce()?,"phraseKey":phrase,"expiresAt":expires},"expiresAt":expires});
        self.plans.insert(
            plan,
            Plan {
                queue: None,
                patch: None,
                force,
                command: None,
                setup: None,
                deadline: Instant::now() + Duration::from_secs(120),
                binding: q.binding.clone(),
                revision: q.revision,
                epoch: q.epoch,
                preview: preview.clone(),
            },
        );
        Ok(envelope(q, preview))
    }
    fn execute(&mut self, rt: &mut Runtime, q: &Query, id: &str) -> Result<Reply> {
        let b = &q.body;
        let fields: &[&str] = if q.role == lasso_api::Role::Admin
            && b["confirmationId"].is_null()
            && b["confirmationResponse"].is_null()
        {
            &["idempotencyKey", "expectedRevision", "planId"]
        } else {
            &[
                "idempotencyKey",
                "confirmationId",
                "confirmationResponse",
                "expectedRevision",
                "planId",
            ]
        };
        if b.as_object().is_none_or(|o| {
            o.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "idempotencyKey"
                        | "confirmationId"
                        | "confirmationResponse"
                        | "expectedRevision"
                        | "planId"
                )
            })
        }) || fields.iter().any(|k| {
            !b[k].as_str().is_some_and(|s| {
                !s.is_empty()
                    && s.len() <= 128
                    && s.bytes().all(|c| c.is_ascii_graphic() || c == b' ')
            })
        }) {
            return Ok(reject(400, "invalid_request"));
        }
        let key = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "operator",
                &q.binding,
                &b["idempotencyKey"]
            ))?)
        );
        if rt.retired_operation(&key) {
            return Ok(reject(409, "operation_archived"));
        }
        let fingerprint = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                id,
                &b["planId"],
                &b["confirmationId"],
                &b["confirmationResponse"],
                &b["expectedRevision"]
            ))?)
        );
        if let Some(r) = self.records.get(&key) {
            if r.binding != q.binding || r.fingerprint != fingerprint {
                return Ok(reject(409, "idempotency_conflict"));
            }
            return Ok(envelope(
                q,
                json!({"kind":"accepted","operation":r.operation}),
            ));
        }
        if self.setup_run.is_some() {
            return Ok(reject(409, "operation_busy"));
        }
        if self.records.len() >= 128 {
            return Ok(reject(409, "operation_capacity"));
        }
        let plan = b["planId"].as_str().unwrap();
        let Some(p) = self.plans.get(plan) else {
            return Ok(reject(409, "confirmation_required"));
        };
        let v = &p.preview;
        if (fields.len() == 3
            && (v["actionId"] != "update_check" || v["confirmation"]["required"] != false))
            || p.binding != q.binding
            || v["serviceId"] != id
            || v["expectedRevision"] != b["expectedRevision"]
            || v["confirmation"]["id"] != b["confirmationId"]
            || v["confirmation"]["phraseKey"] != b["confirmationResponse"]
            || v["expiresAt"].as_str().unwrap() <= stamp(0).as_str()
        {
            return Ok(reject(409, "confirmation_required"));
        }
        let patch = p.patch.clone();
        let queue = p.queue.clone();
        if q.role == lasso_api::Role::Admin
            && v["actionId"] == "update_install"
            && operator_updates::form(rt, q, id)["expectedRevision"] != v["expectedRevision"]
        {
            return Ok(reject(409, "revision_conflict"));
        }
        let removal = v["actionId"] == removal::ACTION;
        let force = p.force;
        let command = p.command.clone();
        let setup = p.setup.clone();
        let action = if removal {
            if self.reserved.is_some()
                || q.role != lasso_api::Role::Admin
                || v["definitionRevision"] != q.digest
                || !rt
                    .removal_revision(id)
                    .is_ok_and(|r| v["expectedRevision"] == r)
            {
                return Ok(reject(409, "binding_stale"));
            }
            removal::ACTION.to_owned()
        } else if patch.is_some() {
            if q.role != lasso_api::Role::Admin
                || v["actionId"] != "config_patch"
                || v["expectedRevision"] != q.digest
                || rt.patch_source(id).ok().as_ref() != patch.as_ref().map(|p| p.source_hash())
            {
                return Ok(reject(409, "binding_stale"));
            }
            "config_patch".to_owned()
        } else if let Some(intent) = &queue {
            if !intent.validate(&self.queue_pages, rt, q) {
                return Ok(reject(409, "revision_conflict"));
            }
            "queue_plan_execute".to_owned()
        } else if let Some((name, bound)) = &command {
            if q.role != lasso_api::Role::Admin
                || !service_reload::command(&v["actionId"])
                || (if v["actionId"] == service_reload::ACTION {
                    name != "reload"
                        || service_reload::admitted(rt, id).ok().as_ref() != Some(bound)
                } else {
                    selected_actions::check(rt, id, name, false).ok().as_ref() != Some(bound)
                })
            {
                return Ok(reject(409, "binding_stale"));
            }
            v["actionId"].as_str().unwrap().to_owned()
        } else {
            verb(v["actionId"].as_str().unwrap()).unwrap().to_owned()
        };
        let restore = v["revisionId"].is_string().then(|| v.clone());
        if let Some(plan) = &restore
            && (q.role != lasso_api::Role::Admin
                || action != "configure"
                || plan["expectedRevision"] != q.digest
                || rt
                    .restore_candidate(
                        id,
                        plan["revisionId"].as_str().unwrap(),
                        plan["backupHash"].as_str().unwrap(),
                        plan["currentHash"].as_str().unwrap(),
                    )
                    .is_err())
        {
            return Ok(reject(409, "binding_stale"));
        }
        if action == "setup_step_run" {
            let Some((name, bound)) = &setup else {
                return Ok(reject(409, "confirmation_required"));
            };
            if !(q.role == lasso_api::Role::Configuration
                || (q.role == lasso_api::Role::Admin && plan.starts_with("selected-")))
                || (if q.role == lasso_api::Role::Configuration && !plan.starts_with("selected-") {
                    rt.mcp_setup_binding(id, name)
                } else {
                    rt.setup_binding(id, name)
                })
                .ok()
                .as_ref()
                    != Some(bound)
            {
                return Ok(reject(409, "confirmation_required"));
            }
        }
        let now = stamp(0);
        let deferred = matches!(action.as_str(), "update_check" | "update_download");
        if deferred && self.reserved.is_some() {
            return Ok(reject(409, "operation_busy"));
        }
        let mut operation = json!({"operationId":format!("mcp-operation-{}",nonce()?),"actionId":v["actionId"],"serviceId":id,"targets":[id],"status":"running","phase":"preflight","outcome":null,"correlationId":q.request_id,"createdAt":now,"updatedAt":now,"expiresAt":stamp(86400),"cancellationSupported":false});
        let selected_setup =
            setup.is_some() && plan.starts_with("selected-") && q.role == lasso_api::Role::Admin;
        if selected_setup && rt.command_occupies_service(id) {
            return Ok(reject(409, "operation_busy"));
        }
        if selected_setup
            && self.records.values().any(|r| {
                r.operation["serviceId"] == id
                    && r.operation["actionId"] == "setup_step_run"
                    && r.operation["status"] == "unknown_after_crash"
            })
        {
            return Ok(reject(409, "setup_custody_unknown"));
        }
        if action == "declared_action_run" || selected_setup {
            operation["cancellationSupported"] = json!(true);
        }
        if queue.is_some() {
            operation["operationId"] = json!(format!("queue-operation-{}", nonce()?));
        }
        if deferred {
            operation["status"] = json!("queued");
            operation["phase"] = json!("queued");
            operation["cancellationSupported"] = json!(true);
        }
        let confirmed_targets = serde_json::from_value(v["targets"].clone())?;
        if rt.broker_effect_allowed().is_err() {
            return Ok(reject(409, "authority_changed"));
        }
        self.plans.remove(plan);
        self.records.insert(
            key.clone(),
            Record {
                queue: queue.as_ref().map(|i| i.receipt(&b["expectedRevision"])),
                flags: vec![],
                binding: q.binding.clone(),
                fingerprint,
                confirmed_targets,
                operation,
            },
        );
        // Include existing workspace documents, generation growth and the
        // largest potential lifecycle delta for the confirmed targets.
        let reserve = if queue.is_some() { 32768 } else { 8192 }
            + self.records[&key]
                .confirmed_targets
                .iter()
                .map(|id| 512 + 8 * id.len())
                .sum::<usize>();
        if !rt.operations_fit(&serde_json::to_value(&self.records)?, reserve)? {
            self.records.remove(&key);
            return Ok(reject(409, "operation_capacity"));
        }
        if let Err(err) = self.save(rt) {
            self.records.remove(&key);
            return Err(err);
        }
        if selected_setup {
            let (name, bound) = setup.context("missing selected setup")?;
            match rt.begin_selected_setup(id, &name, &bound) {
                Ok(()) => self.setup_run = Some((key.clone(), q.epoch)),
                Err(_) => {
                    finish(&mut self.records.get_mut(&key).unwrap().operation, "failed");
                    self.save(rt)?;
                }
            }
            return Ok(envelope(
                q,
                json!({"kind":"accepted","operation":self.records[&key].operation}),
            ));
        }
        if let Some((name, approved)) = command {
            return self.dispatch_selected(rt, q, id, &key, &name, &approved);
        }
        if deferred {
            if q.role == lasso_api::Role::Admin {
                let mut query = q.clone();
                query.revision = rt.revision();
                self.reserved = Some(Reservation {
                    key: key.clone(),
                    query,
                    dispatch_at: Instant::now() + Duration::from_millis(750),
                });
            }
            return Ok(envelope(
                q,
                json!({"kind":"accepted","operation":self.records[&key].operation}),
            ));
        }
        if let Some(intent) = queue {
            let status = intent.run(rt, &key);
            finish(&mut self.records.get_mut(&key).unwrap().operation, status);
            self.save(rt)?;
            return Ok(envelope(
                q,
                json!({"kind":"accepted","operation":self.records[&key].operation}),
            ));
        }
        let targets = &self.records[&key].confirmed_targets;
        let batch = if let Some((name, binding)) = setup {
            Some(rt.apply_setup(rt.revision(), id, &name, &binding))
        } else if let Some(act) = runtime_action(&action, id) {
            Some(rt.apply_runtime(rt.revision(), act, targets))
        } else {
            release_action(&action)
                .map(|a| rt.apply_release_with_force(rt.revision(), id, a, false, force))
        };
        let result = if let Some(patch) = patch {
            patch.publish(rt, id, &key)
        } else if let Some(plan) = restore {
            rt.restore_config(id, &plan, &key)
        } else if removal {
            rt.detach_registration(id, b["expectedRevision"].as_str().unwrap(), &key)
        } else if let Some(outcome) = batch {
            if outcome.is_ok() {
                let mut flags = Vec::new();
                for id in targets {
                    let state = rt.dispatch(Request {
                        action: "status".into(),
                        service_id: Some(id.clone()),
                        generation: None,
                        offline: true,
                    })?;
                    flags.push(Flags {
                        id: id.clone(),
                        installed: state["installed"] == true,
                        configured: state["configured"] == true,
                        running: state["running"] == true,
                    });
                }
                self.records.get_mut(&key).unwrap().flags = flags;
            }
            outcome.map(|_| V::Null)
        } else {
            rt.execute_once(
                Request {
                    action,
                    service_id: Some(id.to_owned()),
                    generation: Some(rt.revision()),
                    offline: q.role != lasso_api::Role::Configuration,
                },
                &key,
            )
        };
        let op = &mut self.records.get_mut(&key).unwrap().operation;
        finish(
            op,
            if result.is_ok() {
                "succeeded"
            } else {
                "failed"
            },
        );
        self.save(rt)?;
        Ok(envelope(
            q,
            json!({"kind":"accepted","operation":self.records[&key].operation}),
        ))
    }
}
fn finish(op: &mut V, status: &str) {
    op["cancellationSupported"] = json!(false);
    op["status"] = json!(status);
    op["outcome"] = json!(status);
    op["phase"] = json!(if status == "succeeded" {
        "completed"
    } else {
        status
    });
    op["updatedAt"] = json!(stamp(0));
}

pub fn catalog_receipt(q: &Query, op: V) -> Reply {
    envelope(q, json!({"operation":op}))
}
