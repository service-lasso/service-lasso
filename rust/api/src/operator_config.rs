//! Only the supervisor owns drafts. A queued request cannot supply a replacement
//! document, substitute a catalog hash or extend a plan lifetime.
use super::*;
use lasso_api::config_patch::{draft, form};

#[derive(Clone)]
pub(super) struct Patch {
    hash: String,
    content: String,
}
impl Patch {
    pub(super) fn source_hash(&self) -> &String {
        &self.hash
    }
    pub(super) fn publish(&self, rt: &mut Runtime, id: &str, key: &str) -> Result<V> {
        let body = json!({"expectedRevision":rt.revision(),"expectedHash":self.hash,"content":self.content});
        let (status, _) = rt.save_config_document(id, &body, Some(key))?;
        ensure!(status == 200, "configuration declined");
        let actual = rt.config_document(id)?;
        ensure!(
            actual["content"] == self.content,
            "configuration readback mismatch"
        );
        Ok(V::Null)
    }
}

impl Operations {
    pub fn operator_request(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
        body: &V,
    ) -> Result<Reply> {
        let patch = match action {
            "config-preview" | "config-form" => true,
            "execute" => body["planId"]
                .as_str()
                .is_some_and(|s| s.starts_with("config-patch-")),
            "read" | "cancel" => self.records.values().any(|r| {
                r.operation["operationId"] == id && r.operation["actionId"] == "config_patch"
            }),
            _ => false,
        };
        if !patch {
            return self.selected_request(rt, q, id, action, actor, body);
        }
        let mut scoped = q.clone();
        scoped.binding = format!(
            "slrc_{:x}",
            Sha256::digest([q.binding.as_bytes(), b"/config-patch/", actor].concat())
        );
        scoped.body = body.clone();
        self.handle(rt, &scoped, id, action)
    }
    pub(super) fn config_plan(
        &mut self,
        rt: &Runtime,
        q: &Query,
        id: &str,
        action: &str,
    ) -> Result<Reply> {
        if q.role != lasso_api::Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        let Some(manifest) = rt.inventory.services.get(id) else {
            return Ok(reject(404, "unknown_service"));
        };
        let source = rt.patch_source(id);
        if action == "config-form" {
            let mut data = form(manifest, &q.digest, &q.epoch.to_string(), source.is_ok());
            for field in data["fields"].as_array_mut().unwrap() {
                if !rt.scalar_editable(field["selector"].as_str().unwrap()) {
                    field["readonly"] = json!(true);
                }
            }
            return Ok(envelope(q, data));
        }
        let Ok(source) = source else {
            return Ok(reject(403, "permission_denied"));
        };
        let next = match draft(manifest, &q.body) {
            Ok(v) => v,
            Err(code) => {
                return Ok(reject(
                    if code == "validation_failed" {
                        422
                    } else {
                        400
                    },
                    code,
                ));
            }
        };
        if q.body["expectedRevision"] != q.digest {
            return Ok(reject(409, "revision_conflict"));
        }
        if q.body["operations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| !rt.scalar_editable(op["selector"].as_str().unwrap()))
        {
            return Ok(reject(403, "permission_denied"));
        }
        if &next == manifest || rt.validate_patch(id, &next).is_err() {
            return Ok(reject(422, "validation_failed"));
        }
        if self.plans.len() >= 64 {
            return Ok(reject(429, "preview_limit"));
        }
        let content = format!("{}\n", serde_json::to_string_pretty(&next)?);
        let patch = Patch {
            hash: source,
            content,
        };
        let expires = stamp(300);
        let plan = format!("config-patch-{}", nonce()?);
        let preview = json!({"planId":plan,"serviceId":id,"actionId":"config_patch","definitionRevision":q.digest,"expectedRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":[id],"effects":["materialize_config"],"availability":available(),"confirmation":{"required":true,"id":nonce()?,"phraseKey":format!("confirm config-patch {}",nonce()?),"expiresAt":expires},"expiresAt":expires});
        self.plans.insert(
            plan,
            Plan {
                patch: Some(patch),
                command: None,
                queue: None,
                force: false,
                setup: None,
                deadline: Instant::now() + Duration::from_secs(300),
                binding: q.binding.clone(),
                revision: q.revision,
                epoch: q.epoch,
                preview: preview.clone(),
            },
        );
        Ok(envelope(q, preview))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn expired_scalar_approvals_never_reach_the_ledger_or_editor() -> Result<()> {
        let root = tempfile::tempdir()?;
        let work = root.path().join("work");
        let source = root.path().join("source");
        let catalog = root.path().join("catalog");
        let custodian = root.path().join("custodian");
        drop(lasso_state::create_private_workspace(&work)?);
        fs::create_dir_all(source.join("demo"))?;
        fs::write(
            source.join("demo/service.json"),
            r#"{"id":"demo","name":"Demo"}"#,
        )?;
        fs::write(&custodian, b"unused")?;
        lasso_native::runtime::prepare_catalog(&source, &catalog, &work)?;
        let mut rt = Runtime::open_writable(&work, &catalog, &custodian)?;
        let mut ops = Operations::open(&mut rt)?;
        let before = rt.config_document("demo")?;
        let digest = rt.inventory.digest.clone();
        let q = Query {
            epoch: 1,
            revision: rt.revision(),
            request_id: nonce()?,
            role: lasso_api::Role::Admin,
            method: "POST".into(),
            target: "/api/operator/v2/services/demo/config-preview".into(),
            services: vec![json!({"id":"demo"})],
            audit: vec![],
            body: V::Null,
            binding: format!("slrc_{}", "a".repeat(64)),
            digest: digest.clone(),
        };
        let input = json!({"expectedRevision":digest,"operations":[{"op":"set","selector":"monitoring.enabled","value":true}]});
        for wall_clock in [false, true] {
            let (status, result) =
                ops.operator_request(&mut rt, &q, "demo", "config-preview", &[1; 32], &input)?;
            assert_eq!(status, 200);
            let preview = &result["data"];
            let plan = ops
                .plans
                .get_mut(preview["planId"].as_str().unwrap())
                .unwrap();
            if wall_clock {
                plan.preview["expiresAt"] = json!(stamp(-1));
            } else {
                plan.deadline = Instant::now();
            }
            let body = json!({"planId":preview["planId"],"confirmationId":preview["confirmation"]["id"],"confirmationResponse":preview["confirmation"]["phraseKey"],"expectedRevision":digest,"idempotencyKey":"expired"});
            let reply = ops.operator_request(&mut rt, &q, "demo", "execute", &[1; 32], &body)?;
            assert_eq!(reply, reject(409, "confirmation_required"));
            assert!(ops.records.is_empty());
            assert_eq!(rt.revision(), q.revision);
            assert_eq!(rt.config_document("demo")?, before);
        }
        rt.shutdown()
    }
}
