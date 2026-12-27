//! Actor-scoped, retain-only operator plans. Never dispatch a generic verb.
use super::*;
pub(super) const ACTION: &str = "service_remove_retain_data";
fn scope(q: &Query, actor: &[u8; 32]) -> String {
    format!(
        "slrc_{:x}",
        Sha256::digest([q.binding.as_bytes(), b"/removal/", actor].concat())
    )
}
impl Operations {
    pub fn removal_route(&self, q: &Query, id: &str, action: &str, actor: &[u8; 32]) -> bool {
        match action {
            "removal-form" => true,
            "preview" | "execute" => q.body["actionId"] == ACTION,
            "read" | "cancel" => self
                .records
                .values()
                .any(|r| r.operation["operationId"] == id && r.binding == scope(q, actor)),
            _ => false,
        }
    }
    pub fn removal_request(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
        body: &V,
    ) -> Result<Reply> {
        ensure!(rt.revision() == q.revision, "stale query");
        ensure!(
            rt.operations()?.unwrap_or(json!({})) == serde_json::to_value(&self.records)?,
            "ledger recovery required"
        );
        let denied = q.role != lasso_api::Role::Admin;
        if denied && !(q.role == lasso_api::Role::Observer && action == "removal-form") {
            return Ok(reject(403, "permission_denied"));
        }
        let mut scoped = q.clone();
        scoped.binding = scope(q, actor);
        if matches!(action, "read" | "cancel") {
            return self.handle(rt, &scoped, id, action);
        }
        if action == "execute" {
            if body.as_object().is_none_or(|o| o.len() != 7)
                || body["actionId"] != ACTION
                || body["confirm"] != true
                || !body["planId"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("remove-"))
            {
                return Ok(reject(400, "invalid_request"));
            }
            scoped.body = body.clone();
            let o = scoped.body.as_object_mut().unwrap();
            o.remove("actionId");
            o.remove("confirm");
            return self.handle(rt, &scoped, id, "execute");
        }
        let revision = if denied {
            Err("permission_denied")
        } else if self.reserved.is_some() {
            Err("source_unavailable")
        } else {
            rt.removal_revision(id)
        };
        if action == "removal-form" {
            let availability = match revision.as_ref() {
                Ok(_) => available(),
                Err(code) => json!({"supported":true,"available":false,"reasonCode":code}),
            };
            let categories = [
                "runtime_artifacts",
                "config",
                "userdata",
                "backups",
                "logs",
                "private_recovery",
            ]
            .map(|code| {
                let disposition = if code != "runtime_artifacts" {
                    "retain"
                } else if revision.is_ok() {
                    "eligible_remove"
                } else {
                    "unknown"
                };
                json!({"code":code,"disposition":disposition})
            });
            return Ok(envelope(
                q,
                json!({"serviceId":id,"definitionRevision":q.digest,"generation":q.revision.to_string(),"categories":categories,"availability":availability,"expectedRevision":revision.ok()}),
            ));
        }
        if action != "preview"
            || body.as_object().is_none_or(|o| o.len() != 4)
            || body["actionId"] != ACTION
            || body["input"] != json!({"retainData":true})
            || !body["expectedRevision"].is_string()
            || !body["definitionRevision"].is_string()
        {
            return Ok(reject(400, "invalid_request"));
        }
        let Ok(expected) = revision else {
            return Ok(reject(409, "binding_stale"));
        };
        if body["expectedRevision"] != expected || body["definitionRevision"] != q.digest {
            return Ok(reject(409, "binding_stale"));
        }
        self.plans.retain(|_, p| {
            p.deadline > Instant::now() && p.epoch == q.epoch && p.revision == q.revision
        });
        if self.plans.len() >= 64 {
            return Ok(reject(429, "preview_limit"));
        }
        let plan = format!("remove-{}", nonce()?);
        let expires = stamp(120);
        let preview = json!({"planId":plan,"serviceId":id,"actionId":ACTION,"definitionRevision":q.digest,"expectedRevision":expected,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":[id],"effects":["detach_registration","remove_eligible_artifact","retain_data","retain_recovery"],"availability":available(),"confirmation":{"required":true,"id":nonce()?,"phraseKey":format!("confirm service-remove-retain-data {}",nonce()?),"expiresAt":expires},"expiresAt":expires});
        self.plans.insert(
            plan,
            Plan {
                force: false,
                patch: None,
                queue: None,
                command: None,
                setup: None,
                deadline: Instant::now() + Duration::from_secs(120),
                binding: scoped.binding,
                revision: q.revision,
                epoch: q.epoch,
                preview: preview.clone(),
            },
        );
        Ok(envelope(q, preview))
    }
}
