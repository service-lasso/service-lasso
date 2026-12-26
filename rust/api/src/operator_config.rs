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
            return self.handle(rt, q, id, action);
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
