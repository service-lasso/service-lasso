//! Bind registration to an authenticated actor, immutable release and live owner.
//! The owner asks the HTTP adapter to resolve the release outside its dispatch loop.
//! Source bytes stay outside the policy worker and are validated again on return.
use super::*;
use lasso_native::runtime::{
    RegistrationClaim,
    registration::{APPROVED, Selection},
};

pub(super) struct Prepared {
    actor: String,
    epoch: u64,
    revision: u64,
    deadline: Instant,
    selection: Selection,
    preview: V,
}
fn digest(v: &V) -> String {
    format!("{:x}", Sha256::digest(v.to_string()))
}
fn accepted(q: &Query, op: V) -> Reply {
    envelope(q, json!({"kind":"accepted","operation":op}))
}
fn resolve(s: &Selection) -> Result<Reply> {
    Ok((100, serde_json::to_value(s)?))
}
impl Operations {
    pub fn registration(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        manifest: Option<&[u8]>,
    ) -> Result<Reply> {
        if action == "registration-read" {
            return Ok(match rt.registration_operation(&q.binding, id) {
                Some(op) => envelope(q, json!({"operation":op})),
                None => reject(404, "operation_not_found"),
            });
        }
        let allowed = q.role == lasso_api::Role::Admin;
        let revision = format!(
            "register-{}",
            digest(&json!([q.binding, q.digest, q.epoch, q.revision, APPROVED]))
        );
        if action == "registration-availability" {
            let availability = if !allowed {
                json!({"supported":true,"available":false,"reasonCode":"permission_denied"})
            } else if !rt.registration_ready() {
                json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"})
            } else {
                available()
            };
            return Ok(envelope(
                q,
                json!({"availability":availability,"expectedRevision":revision,"allowlist":APPROVED.iter().map(|s|json!({"repo":s})).collect::<Vec<_>>()}),
            ));
        }
        if !allowed {
            return Ok(reject(403, "permission_denied"));
        }
        self.registrations.retain(|_, p| {
            p.epoch == q.epoch && p.revision == q.revision && p.deadline > Instant::now()
        });
        let b = &q.body;
        let preview = action == "registration-preview";
        let fields = if preview {
            [
                "expectedRevision",
                "repo",
                "tag",
                "expectedCommit",
                "expectedManifestSha256",
            ]
        } else {
            [
                "planId",
                "expectedRevision",
                "idempotencyKey",
                "confirmationId",
                "confirmationResponse",
            ]
        };
        if b.as_object().is_none_or(|o| o.len() != 5)
            || fields.iter().any(|k| {
                !b[k]
                    .as_str()
                    .is_some_and(|v| !v.is_empty() && v.len() <= 200)
            })
        {
            return Ok(reject(400, "invalid_request"));
        }
        if preview {
            let mut body = b.clone();
            body.as_object_mut().unwrap().remove("expectedRevision");
            let selection: Selection = serde_json::from_value(body)?;
            if !selection.valid() {
                return Ok(reject(400, "invalid_request"));
            }
            if !selection.approved() {
                return Ok(reject(403, "unapproved_release"));
            }
            if b["expectedRevision"] != revision {
                return Ok(reject(409, "revision_conflict"));
            }
            if !rt.registration_ready() {
                return Ok(reject(409, "dependency_blocked"));
            }
            if self.registrations.len() >= 64 {
                return Ok(reject(429, "preview_limit"));
            }
            let Some(bytes) = manifest else {
                return resolve(&selection);
            };
            let Ok(target) = rt.registration_target(&selection, bytes) else {
                return Ok(reject(409, "release_manifest_mismatch"));
            };
            let plan = format!("register-{}", nonce()?);
            let mut public = serde_json::to_value(&selection)?;
            public["targetServiceId"] = json!(target);
            let preview = json!({"planId":plan,"expectedRevision":revision,"selection":public,"confirmation":{"required":true,"id":format!("mcp-confirmation-{}",nonce()?),"phraseKey":format!("confirm service-install {}",nonce()?)},"expiresAt":stamp(300)});
            self.registrations.insert(
                plan,
                Prepared {
                    actor: q.binding.clone(),
                    epoch: q.epoch,
                    revision: q.revision,
                    deadline: Instant::now() + Duration::from_secs(300),
                    selection,
                    preview: preview.clone(),
                },
            );
            return Ok(envelope(q, preview));
        }
        if action != "registration-execute" {
            return Ok(reject(400, "invalid_request"));
        }
        let token = b["idempotencyKey"].as_str().unwrap();
        if !(8..=128).contains(&token.len())
            || !token.as_bytes()[0].is_ascii_alphanumeric()
            || !token
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"._-".contains(&v))
        {
            return Ok(reject(400, "invalid_request"));
        }
        let key = digest(&json!(["register", q.binding, token]));
        let fingerprint = digest(&json!(fields.map(|k| &b[k])));
        match rt.registration_replay(&key, &q.binding, &fingerprint) {
            Ok(Some(op)) => return Ok(accepted(q, op)),
            Err(_) => return Ok(reject(409, "idempotency_key_reused")),
            _ => (),
        }
        if b["expectedRevision"] != revision {
            return Ok(reject(409, "revision_conflict"));
        }
        let plan = b["planId"].as_str().unwrap();
        let Some(p) = self.registrations.get(plan) else {
            return Ok(reject(409, "confirmation_required"));
        };
        if p.actor != q.binding
            || p.preview["expectedRevision"] != revision
            || p.preview["confirmation"]["id"] != b["confirmationId"]
            || p.preview["confirmation"]["phraseKey"] != b["confirmationResponse"]
            || p.preview["expiresAt"].as_str().unwrap() <= stamp(0).as_str()
        {
            return Ok(reject(409, "confirmation_required"));
        }
        let Some(bytes) = manifest else {
            return resolve(&p.selection);
        };
        let Ok(service) = rt.registration_target(&p.selection, bytes) else {
            return Ok(reject(409, "revision_conflict"));
        };
        if p.preview["selection"]["targetServiceId"] != service {
            return Ok(reject(409, "revision_conflict"));
        }
        let claim = RegistrationClaim {
            actor: q.binding.clone(),
            service,
            operation: format!("sro_{}", nonce()?),
            fingerprint,
            selection: p.selection.clone(),
        };
        self.registrations.remove(plan);
        match rt.register_manifest(q.revision, &key, claim, bytes) {
            Ok(op) => Ok(accepted(q, op)),
            // No state was claimed. A transaction failure fences the runtime
            // and still propagates so the supervisor can recover the journal.
            Err(_) if rt.registration_ready() => Ok(reject(409, "dependency_blocked")),
            Err(e) => Err(e),
        }
    }
}
