//! The worker only receives the public query. A second owner pass validates
//! the session and package selection after bounded, off-loop release I/O.
use super::*;
use lasso_native::{packages::Entry, runtime::RegistrationClaim};
pub(super) struct Plan {
    actor: String,
    revision: String,
    deadline: Instant,
    preview: V,
}
fn digest(v: &V) -> String {
    format!("{:x}", Sha256::digest(v.to_string()))
}
fn rows(rt: &Runtime, entries: &[Entry]) -> Vec<V> {
    let display = super::super::display;
    entries.iter().map(|p|{
        let service=rt.package_service(&p.package,&p.repo);
        json!({"rowId":p.package,"packageId":p.package,"displayName":display(&json!(p.name),&p.package),
            "category":display(&json!(p.category),"other"),"approved":true,"installed":service.is_some(),
            "serviceId":service.map(|m| &m["id"]),"installedVersion":service.filter(|m|m["version"].is_string()).map(|m|display(&m["version"],"unknown"))})
    }).collect()
}
impl Operations {
    pub fn catalog(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        id: &str,
        action: &str,
        source: Option<&super::super::CatalogData>,
    ) -> Result<Reply> {
        if action == "catalog-list" {
            let reply = self.pages.page(q, || Some(rows(rt, &source?.0)))?;
            return Ok(if source.is_none() && reply.0 == 503 {
                (101, json!(""))
            } else {
                reply
            });
        }
        if q.role != lasso_api::Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        let b = &q.body;
        let fields: &[&str] = match action {
            "catalog-preview" => &["expectedRevision"],
            "catalog-execute" => &[
                "planId",
                "expectedRevision",
                "confirmationId",
                "confirmationResponse",
                "idempotencyKey",
            ],
            _ => &[],
        };
        if !fields.is_empty()
            && (b.as_object().is_none_or(|o| o.len() != fields.len())
                || fields.iter().any(|k| {
                    !b[*k]
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && s.len() <= 200)
                }))
        {
            return Ok(reject(400, "invalid_request"));
        }
        let token = b["idempotencyKey"].as_str().unwrap_or_default();
        let key = digest(&json!(["catalog", q.binding, token]));
        let fingerprint = digest(&json!([
            id,
            fields.iter().map(|k| &b[*k]).collect::<Vec<_>>()
        ]));
        self.catalog_plans
            .retain(|_, p| p.deadline > Instant::now());
        if action == "catalog-execute" {
            if !(8..=128).contains(&token.len())
                || !token.as_bytes()[0].is_ascii_alphanumeric()
                || !token
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            {
                return Ok(reject(400, "invalid_request"));
            }
            match rt.registration_replay(&key, &q.binding, &fingerprint) {
                Ok(Some(op)) => return Ok(envelope(q, json!({"kind":"accepted","operation":op}))),
                Err(_) => return Ok(reject(409, "idempotency_key_reused")),
                _ => (),
            }
            let Some(p) = self.catalog_plans.get(b["planId"].as_str().unwrap()) else {
                return Ok(reject(409, "confirmation_required"));
            };
            if p.actor != q.binding
                || p.revision != b["expectedRevision"]
                || p.preview["selection"]["packageId"] != id
                || p.preview["confirmation"]["id"] != b["confirmationId"]
                || p.preview["confirmation"]["phraseKey"] != b["confirmationResponse"]
                || p.preview["expiresAt"].as_str().unwrap() <= stamp(0).as_str()
            {
                return Ok(reject(409, "confirmation_required"));
            }
        }
        let Some((entries, Some(r))) = source else {
            return Ok((101, json!(id)));
        };
        let selection = &r.selection;
        if selection["packageId"] != id
            || !entries
                .iter()
                .any(|e| e.package == id && selection["source"] == e.repo)
        {
            return Ok(reject(409, "revision_conflict"));
        }
        let revision = format!(
            "catalog-{}",
            digest(&json!([
                q.epoch, q.revision, q.digest, q.binding, selection
            ]))
        );
        let allowed = rt
            .package_service(id, selection["source"].as_str().unwrap())
            .is_none()
            && rt.package_target(r).is_ok();
        if action == "catalog-availability" {
            let availability = if allowed {
                available()
            } else {
                json!({"supported":true,"available":false,"reasonCode":"dependency_blocked"})
            };
            return Ok(envelope(
                q,
                json!({"actionId":"service_install","expectedRevision":revision,"selection":selection,"availability":availability,"confirmationPolicy":"required"}),
            ));
        }
        if revision != b["expectedRevision"] {
            return Ok(reject(409, "revision_conflict"));
        }
        if !allowed {
            return Ok(reject(422, "dependency_blocked"));
        }
        if action == "catalog-preview" {
            if self.catalog_plans.len() >= 128 {
                return Ok(reject(503, "busy"));
            }
            let plan = format!("mcp-plan-{}", nonce()?);
            let expires = stamp(300);
            let preview = json!({"scope":"catalog","actionId":"service_install","planId":plan,"expectedRevision":revision,"generation":q.revision.to_string(),"selection":selection,"targets":[selection["serviceId"]],"effects":["catalog_install"],"confirmation":{"required":true,"id":format!("mcp-confirmation-{}",nonce()?),"phraseKey":format!("confirm service-install {}",nonce()?),"expiresAt":expires},"expiresAt":expires});
            self.catalog_plans.insert(
                plan,
                Plan {
                    actor: q.binding.clone(),
                    revision,
                    preview: preview.clone(),
                    deadline: Instant::now() + Duration::from_secs(300),
                },
            );
            return Ok(envelope(q, preview));
        }
        let claim = RegistrationClaim {
            actor: q.binding.clone(),
            fingerprint,
            service: selection["serviceId"].as_str().unwrap().into(),
            operation: format!("mcp-operation-{}", nonce()?),
            selection: r,
        };
        self.catalog_plans.remove(b["planId"].as_str().unwrap());
        match rt.register_package(q.revision, &key, claim) {
            Ok(op) => Ok(envelope(q, json!({"kind":"accepted","operation":op}))),
            Err(_) if rt.registration_ready() => Ok(reject(409, "dependency_blocked")),
            Err(e) => Err(e),
        }
    }
}
