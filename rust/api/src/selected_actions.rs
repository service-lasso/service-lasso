//! V2 selections carry a name only. Private input and program identity are
//! resolved by the supervisor, never by the policy process or the caller.
use super::*;
use lasso_api::action_forms::{build, selection};
use lasso_native::runtime::{CommandInput, CommandOrigin, commands::Outcome};

#[path = "service_reload.rs"]
pub(super) mod service_reload;
fn input(params: &V) -> CommandInput<'_> {
    CommandInput {
        params,
        inline: None,
        reference_id: None,
        confirmed: true,
        origin: CommandOrigin::Manual,
    }
}
fn scope(q: &Query, actor: &[u8; 32]) -> String {
    format!(
        "slrc_{:x}",
        Sha256::digest([q.binding.as_bytes(), b"/selected/", actor].concat())
    )
}
pub(super) fn check(rt: &Runtime, id: &str, name: &str, setup: bool) -> Result<String> {
    if setup {
        rt.setup_binding(id, name)
    } else {
        rt.command_action_binding(id, name, input(&json!({})))
    }
}
fn grant(rt: &Runtime, id: &str, name: &str, setup: bool) -> V {
    let action = &rt.inventory.services[id]["actions"][name];
    if !setup && action["payload"]["required"] == true {
        return json!({"supported":false,"available":false,"reasonCode":"unsupported_capability"});
    }
    if !setup
        && action["permissions"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    {
        return json!({"supported":true,"available":false,"reasonCode":"permission_denied"});
    }
    if check(rt, id, name, setup).is_ok() {
        available()
    } else {
        json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"})
    }
}
impl Operations {
    pub fn selected_request(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
        body: &V,
    ) -> Result<Reply> {
        if action == "lifecycle-availability" && q.role == lasso_api::Role::Admin {
            return Ok(service_reload::grants(rt, q, id));
        }
        let binding = scope(q, actor);
        let selected = match action {
            "action-form" | "setup-form" => true,
            "preview" => matches!(
                body["actionId"].as_str(),
                Some("declared_action_run" | "setup_step_run" | "service_reload")
            ),
            "execute" => body["planId"]
                .as_str()
                .is_some_and(|s| s.starts_with("selected-")),
            "read" | "cancel" => self
                .records
                .values()
                .any(|r| r.binding == binding && r.operation["operationId"] == id),
            _ => false,
        };
        if !selected {
            if action == "preview" {
                let mut local = q.clone();
                local.body = body.clone();
                return self.http_handle(rt, &local, id, action, actor);
            }
            return self.http_handle(rt, q, id, action, actor);
        }
        if q.role != lasso_api::Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        let mut scoped = q.clone();
        scoped.binding = binding;
        scoped.body = body.clone();
        if matches!(action, "action-form" | "setup-form") {
            let setup = action == "setup-form";
            let Some(manifest) = rt.inventory.services.get(id) else {
                return Ok(reject(404, "unknown_service"));
            };
            return Ok(
                match build(manifest, &q.digest, setup, |name| {
                    grant(rt, id, name, setup)
                }) {
                    Ok(data) => envelope(q, data),
                    Err(code) => reject(if code == "limit_exceeded" { 400 } else { 503 }, code),
                },
            );
        }
        if action == "cancel" {
            if *body != json!({}) {
                return Ok(reject(400, "invalid_request"));
            }
            let Some((key, r)) = self
                .records
                .iter()
                .find(|(_, r)| r.binding == scoped.binding && r.operation["operationId"] == id)
            else {
                return Ok(reject(404, "operation_not_found"));
            };
            if r.operation["actionId"] == "setup_step_run"
                && self.setup_run.as_deref() == Some(key.as_str())
                && rt.cancel_selected_setup().is_ok()
            {
                return Ok(envelope(
                    q,
                    json!({"operationId":id,"actionId":"setup_step_run","status":"requested"}),
                ));
            }
            if r.operation["actionId"] == "declared_action_run"
                && r.operation["status"] == "running"
                && rt.cancel_command(&r.binding[5..], key).is_ok()
            {
                return Ok(envelope(
                    q,
                    json!({"operationId":id,"actionId":"declared_action_run","status":"requested"}),
                ));
            }
        }
        if action != "preview" {
            let reply = self.handle(rt, &scoped, id, action)?;
            if action == "execute" && reply.1["data"]["kind"] == "accepted" {
                let op = &reply.1["data"]["operation"];
                if op["status"] == "running"
                    && op["actionId"] == "setup_step_run"
                    && let Some((key, _)) = self
                        .records
                        .iter()
                        .find(|(_, r)| r.operation["operationId"] == op["operationId"])
                {
                    self.selected_custody.insert(key.clone(), (*actor, q.epoch));
                }
            }
            return Ok(reply);
        }
        self.plans.retain(|_, p| {
            p.deadline > Instant::now() && p.epoch == q.epoch && p.revision == q.revision
        });
        if self.plans.len() >= 64 {
            return Ok(reject(429, "preview_limit"));
        }
        if !body.as_object().is_some_and(|o| {
            o.len() == 4
                && o.contains_key("definitionRevision")
                && o.contains_key("expectedRevision")
        }) {
            return Ok(reject(400, "invalid_request"));
        }
        let kind = body["actionId"].as_str().unwrap();
        if kind == service_reload::ACTION {
            return self.preview_reload(rt, &scoped, id);
        }
        let Some(name) = selection(kind, &body["input"]) else {
            return Ok(reject(400, "invalid_request"));
        };
        let setup = kind == "setup_step_run";
        let Some(m) = rt.inventory.services.get(id) else {
            return Ok(reject(404, "unknown_service"));
        };
        let items = if setup {
            &m["setup"]["steps"]
        } else {
            &m["actions"]
        };
        if items.get(&name).is_none() {
            return Ok(reject(404, "not_found"));
        }
        if body["definitionRevision"] != q.digest || body["expectedRevision"] != q.digest {
            return Ok(reject(409, "revision_conflict"));
        }
        let roster = build(m, &q.digest, setup, |n| {
            if n == name {
                grant(rt, id, n, setup)
            } else {
                V::Null
            }
        });
        let Ok(roster) = roster else {
            return Ok(reject(409, "source_unavailable"));
        };
        let rows = if setup {
            &roster["steps"]
        } else {
            &roster["actions"]
        };
        if !rows
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["availability"]["available"] == true)
        {
            return Ok(reject(409, "dependency_blocked"));
        }
        let Ok(bound) = check(rt, id, &name, setup) else {
            return Ok(reject(409, "dependency_blocked"));
        };
        let plan = format!("selected-{}", nonce()?);
        let expires = stamp(120);
        let effect = if setup {
            "run_setup"
        } else {
            "run_declared_action"
        };
        let preview = json!({"serviceId":id,"actionId":kind,"definitionRevision":q.digest,"expectedRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"planId":plan,"targets":[id],"effects":[effect],"availability":available(),"confirmation":{"required":true,"id":nonce()?,"phraseKey":format!("confirm {} {}",kind.replace('_',"-"),nonce()?),"expiresAt":expires},"expiresAt":expires});
        let pair = (name, bound);
        self.plans.insert(
            plan,
            Plan {
                patch: None,
                queue: None,
                force: false,
                setup: setup.then(|| pair.clone()),
                command: (!setup).then_some(pair),
                deadline: Instant::now() + Duration::from_secs(120),
                binding: scoped.binding,
                revision: q.revision,
                epoch: q.epoch,
                preview: preview.clone(),
            },
        );
        Ok(envelope(q, preview))
    }
    pub fn reconcile_selected(&mut self, rt: &mut Runtime) -> Result<()> {
        let mut changed = false;
        for (key, r) in &mut self.records {
            if !service_reload::command(&r.operation["actionId"])
                || r.operation["status"] != "running"
            {
                continue;
            }
            let status = match rt.command_run(&r.binding[5..], key) {
                Some(run) => match run.outcome {
                    Outcome::Claimed => continue,
                    Outcome::Exited if run.exit_code == Some(0) => "succeeded",
                    Outcome::Cancelled => "cancelled",
                    Outcome::TimedOut | Outcome::Exited => "failed",
                    Outcome::Uncertain => "unknown_after_crash",
                },
                None => "unknown_after_crash",
            };
            finish(&mut r.operation, status);
            changed = true;
        }
        if changed {
            self.save(rt)?
        }
        Ok(())
    }
    pub(super) fn dispatch_selected(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        key: &str,
        name: &str,
        approved: &str,
    ) -> Result<Reply> {
        let empty = json!({});
        let request = if self.records[key].operation["actionId"] == service_reload::ACTION {
            service_reload::input(&empty)
        } else {
            input(&empty)
        };
        if rt.command_action_binding(id, name, request).ok().as_deref() != Some(approved)
            || rt
                .claim_command(&q.binding[5..], key, id, name, request)
                .is_err()
        {
            finish(&mut self.records.get_mut(key).unwrap().operation, "failed");
            self.save(rt)?;
        }
        Ok(envelope(
            q,
            json!({"kind":"accepted","operation":self.records[key].operation}),
        ))
    }
}

impl Operations {
    pub fn owns_selected(&self, id: &str) -> bool {
        self.records.values().any(|r| {
            r.operation["operationId"] == id
                && matches!(
                    r.operation["actionId"].as_str(),
                    Some("declared_action_run" | "setup_step_run" | "service_reload")
                )
        })
    }
    pub fn selected_replay(&self, q: &Query, actor: &[u8; 32], body: &V) -> bool {
        let binding = scope(q, actor);
        let Ok(bytes) = serde_json::to_vec(&("operator", &binding, &body["idempotencyKey"])) else {
            return false;
        };
        let key = format!("{:x}", Sha256::digest(bytes));
        self.records.get(&key).is_some_and(|r| {
            r.binding == binding
                && matches!(
                    r.operation["actionId"].as_str(),
                    Some("declared_action_run" | "setup_step_run" | "service_reload")
                )
        })
    }
    pub fn selected_command(
        &self,
        q: &Query,
        actor: &[u8; 32],
        reply: &Reply,
    ) -> Option<(String, String)> {
        let binding = scope(q, actor);
        let operation = &reply.1["data"]["operation"];
        if !service_reload::command(&operation["actionId"]) || operation["status"] != "running" {
            return None;
        }
        self.records
            .iter()
            .find(|(_, r)| {
                r.binding == binding && r.operation["operationId"] == operation["operationId"]
            })
            .map(|(key, _)| (binding[5..].to_owned(), key.clone()))
    }
    pub fn setup_active(&self) -> bool {
        self.setup_run.is_some()
            || self.records.values().any(|r| {
                r.operation["actionId"] == "setup_step_run"
                    && r.operation["status"] == "unknown_after_crash"
            })
    }
    pub fn poll_selected(
        &mut self,
        rt: &mut Runtime,
        epoch: Option<u64>,
        auth: &crate::doctor_operations::Authorization,
    ) -> Result<()> {
        for (key, (actor, admitted)) in &self.selected_custody {
            if (epoch != Some(*admitted) || !auth.allows(actor))
                && self.setup_run.as_ref() == Some(key)
            {
                let _ = rt.cancel_selected_setup();
            }
        }
        if let Some(key) = self.setup_run.clone() {
            use lasso_native::runtime::SetupState;
            let state = rt.advance_selected_setup();
            let status = match state {
                SetupState::Pending => None,
                SetupState::Succeeded => Some("succeeded"),
                SetupState::Failed => Some("failed"),
                SetupState::Cancelled => Some("cancelled"),
                SetupState::Unknown => Some("unknown_after_crash"),
            };
            if let Some(status) = status {
                let record = self.records.get_mut(&key).context("missing setup record")?;
                if state == SetupState::Succeeded {
                    for id in &record.confirmed_targets {
                        let v = rt.dispatch(Request {
                            action: "status".into(),
                            service_id: Some(id.clone()),
                            generation: None,
                            offline: true,
                        })?;
                        record.flags.push(Flags {
                            id: id.clone(),
                            installed: v["installed"] == true,
                            configured: v["configured"] == true,
                            running: v["running"] == true,
                        });
                    }
                }
                if record.operation["status"] != status {
                    finish(&mut record.operation, status);
                    if state != SetupState::Unknown {
                        self.setup_run = None;
                    }
                    self.save(rt)?;
                }
            }
        }
        self.selected_custody.retain(|key, _| {
            self.records
                .get(key)
                .is_some_and(|r| r.operation["status"] == "running")
        });
        Ok(())
    }
}
