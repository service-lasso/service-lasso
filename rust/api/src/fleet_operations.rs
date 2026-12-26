//! Runtime HTTP adapter over the existing durable native operation owner.
use super::*;
use anyhow::Context;
use lasso_api::{Role, fleet};
fn role(action: &str) -> Role {
    match action {
        "runtime_start_all" | "runtime_stop_all" => Role::RuntimeAdmin,
        "runtime_reload" => Role::Lifecycle,
        _ => Role::Configuration,
    }
}
impl Operations {
    pub fn fleet_handle(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        body: &V,
        actor: &[u8; 32],
    ) -> Result<Reply> {
        if q.role != Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        ensure!(rt.revision() == q.revision, "stale fleet request");
        let executing = matches!(fleet::route(q), Some(Ok(fleet::Route::Execute)));
        let action = match fleet::body(body, executing) {
            Ok(action) => action,
            Err(code) => return Ok(reject(400, code)),
        };
        let source = &q.body["fleetSource"]["runtime"];
        let mut local = q.clone();
        local.binding = fleet::actor_binding(&q.binding, actor);
        local.role = role(action);
        if !executing {
            if source["runtimeRevision"] != body["expectedRevision"] {
                return Ok(reject(409, "revision_conflict"));
            }
            if source["plans"][action]["availability"]["available"] != true {
                return Ok(reject(422, "dependency_blocked"));
            }
            let autostart = body["autostart"] == true;
            let id = fleet::internal_id(action, autostart);
            local.body = json!({"actionId":action,"expectedRevision":q.digest,"definitionRevision":q.digest});
            let (code, response) = self.handle(rt, &local, id, "preview")?;
            if code != 200 {
                return Ok((code, response));
            }
            let native = &response["data"];
            if native["targets"] != source["plans"][action]["targets"] {
                return Ok(reject(409, "binding_stale"));
            }
            let plan_id = native["planId"]
                .as_str()
                .context("native fleet plan missing")?;
            let plan = self
                .plans
                .get_mut(plan_id)
                .context("native fleet plan missing")?;
            plan.preview["expectedRevision"] = source["runtimeRevision"].clone();
            plan.preview["fleet"] =
                json!({"action":action,"startup":source["startup"]["autostart"]});
            let public = fleet::preview(
                &plan.preview,
                body["expectedRevision"].as_str().unwrap(),
                action,
                autostart,
            );
            return Ok(envelope(q, public));
        }
        let key = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "operator",
                &local.binding,
                &body["idempotencyKey"]
            ))?)
        );
        let id = if let Some(record) = self.records.get(&key) {
            if record.binding != local.binding || record.operation["actionId"] != action {
                return Ok(reject(409, "idempotency_conflict"));
            }
            record.operation["serviceId"]
                .as_str()
                .context("fleet operation target missing")?
                .to_owned()
        } else {
            let Some(plan) = self.plans.get(body["planId"].as_str().unwrap()) else {
                return Ok(reject(409, "confirmation_required"));
            };
            if plan.binding != local.binding
                || plan.preview["fleet"]["action"] != action
                || source["runtimeRevision"] != body["expectedRevision"]
                || plan.preview["expectedRevision"] != body["expectedRevision"]
                || plan.preview["fleet"]["startup"] != source["startup"]["autostart"]
                || plan.preview["targets"] != source["plans"][action]["targets"]
                || source["plans"][action]["availability"]["available"] != true
            {
                return Ok(reject(409, "binding_stale"));
            }
            plan.preview["serviceId"]
                .as_str()
                .context("fleet target missing")?
                .to_owned()
        };
        local.body = json!({"planId":body["planId"],"expectedRevision":body["expectedRevision"],"idempotencyKey":body["idempotencyKey"],"confirmationId":body["confirmationId"],"confirmationResponse":body["confirmationResponse"]});
        let (code, response) = self.handle(rt, &local, &id, "execute")?;
        if code != 200 {
            return Ok((code, response));
        }
        let record = self.records.get(&key).context("fleet operation missing")?;
        Ok(envelope(
            q,
            json!({"kind":"accepted","operation":fleet::operation(&record.operation,&record.confirmed_targets)?}),
        ))
    }
    /// New runtime records are bound to the actual authenticated HTTP actor;
    /// existing service records retain their original binding and read format.
    pub fn http_handle(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
    ) -> Result<Reply> {
        if matches!(action, "read" | "cancel") {
            let mut scoped = q.clone();
            scoped.binding = fleet::actor_binding(&q.binding, actor);
            if let Some(record) = self
                .records
                .values()
                .find(|r| r.binding == scoped.binding && r.operation["operationId"] == id)
            {
                if action == "read" {
                    return Ok(envelope(
                        q,
                        json!({"operation":fleet::operation(&record.operation,&record.confirmed_targets)?}),
                    ));
                }
                return self.handle(rt, &scoped, id, action);
            }
        }
        self.handle(rt, q, id, action)
    }
}
