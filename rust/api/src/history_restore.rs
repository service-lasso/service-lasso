//! Bind a restore to the editor's actual revision and exact original bytes.
//! No replacement content is accepted from a client or stored in a public plan.
use super::*;

fn binding(q: &Query, actor: &[u8; 32]) -> String {
    format!(
        "slrc_{:x}",
        Sha256::digest([q.binding.as_bytes(), b"/restore/", actor].concat())
    )
}
impl Operations {
    pub fn owns_restore(&self, q: &Query, actor: &[u8; 32], id: &str) -> bool {
        let scope = binding(q, actor);
        self.records
            .values()
            .any(|r| r.binding == scope && r.operation["operationId"] == id)
    }
    pub fn restore_request(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        actor: &[u8; 32],
        body: &V,
    ) -> Result<Reply> {
        if q.role != lasso_api::Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        let mut scoped = q.clone();
        scoped.binding = binding(q, actor);
        scoped.body = body.clone();
        if matches!(action, "read" | "cancel") {
            return self.handle(rt, &scoped, id, action);
        }
        let Some(revision) = q
            .target
            .split_once("/config/backups/")
            .and_then(|(_, tail)| tail.split_once("/restore/"))
            .map(|(r, _)| r)
            .filter(|r| {
                !r.is_empty()
                    && r.len() <= 128
                    && r.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        else {
            return Ok(reject(404, "not_found"));
        };
        // Reject revision substitution before checking even a durable replay.
        let prefix = format!("restore-{:x}-", Sha256::digest(revision));
        if action == "restore-execute" {
            if !body["planId"]
                .as_str()
                .is_some_and(|s| s.starts_with(&prefix))
            {
                return Ok(reject(409, "binding_stale"));
            }
            return self.handle(rt, &scoped, id, "execute");
        }
        if body.as_object().is_none_or(|o| o.len() != 1) || !body["expectedRevision"].is_string() {
            return Ok(reject(400, "invalid_request"));
        }
        if body["expectedRevision"] != q.digest {
            return Ok(reject(409, "revision_conflict"));
        }
        self.plans.retain(|_, p| {
            p.deadline > Instant::now() && p.revision == q.revision && p.epoch == q.epoch
        });
        if self.plans.len() >= 64 {
            return Ok(reject(429, "preview_limit"));
        }
        let Ok(source) = rt.config_document(id) else {
            return Ok(reject(403, "permission_denied"));
        };
        let Some(backup) = source["revisions"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["id"] == revision))
        else {
            return Ok(reject(404, "not_found"));
        };
        let before = backup["previousHash"].as_str().unwrap();
        let current = source["hash"].as_str().unwrap();
        if rt.restore_candidate(id, revision, before, current).is_err() {
            return Ok(reject(409, "revision_conflict"));
        }
        let diff = lasso_api::config_history::compare(
            backup["content"].as_str().unwrap(),
            source["content"].as_str().unwrap(),
        )?;
        let plan = format!("{prefix}{}", nonce()?);
        let public = json!({"planId":plan,"revisionId":revision,"expectedRevision":q.digest,"currentHash":current,"backupHash":before,"diffSummary":diff["summary"],"expiresAt":stamp(300),"confirmation":{"required":true,"id":nonce()?,"phraseKey":format!("confirm service-configure {}",nonce()?)}});
        let mut preview = public.clone();
        preview["actionId"] = json!("service_configure");
        preview["targets"] = json!([id]);
        preview["serviceId"] = json!(id);
        self.plans.insert(
            plan,
            Plan {
                force: false,
                patch: None,
                queue: None,
                command: None,
                setup: None,
                deadline: Instant::now() + Duration::from_secs(300),
                binding: scoped.binding,
                revision: q.revision,
                epoch: q.epoch,
                preview,
            },
        );
        Ok(envelope(q, public))
    }
}
