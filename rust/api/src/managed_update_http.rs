//! Separate HTTP Admin confirmation for the one-target lifecycle update contract.
use crate::{Decision, Query, Role};
use anyhow::Result;
use lasso_native::runtime::{ManagedUpdateOptions, Runtime};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
type Reply = (u16, V);
fn hash(value: &V) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn denied(code: &str) -> Reply {
    (409, json!({"error":code}))
}
pub fn route(q: &Query) -> Option<(&'static str, Option<String>)> {
    if q.method != "POST" {
        return None;
    }
    let raw = q.target.strip_prefix("/api/services/")?;
    for action in ["preview", "execute"] {
        if let Some(id) = raw.strip_suffix(&format!("/update/managed/{action}")) {
            return Some((action, crate::update_http::segment(id)));
        }
    }
    None
}
pub fn authorize(q: &Query) -> Option<Decision> {
    let (action, id) = route(q)?;
    Some(if q.role != Role::Admin {
        q.reject(403, "permission_denied")
    } else if id.is_none() {
        q.reject(400, "invalid_service_id")
    } else if !valid(&q.body, action) {
        q.reject(400, "invalid_body")
    } else {
        q.response(200, json!({"managedUpdateRoute":action,"id":id}))
    })
}
fn valid(body: &V, action: &str) -> bool {
    let Some(body) = body.as_object() else {
        return false;
    };
    if action == "preview" {
        body.keys()
            .all(|k| matches!(k.as_str(), "restart" | "force"))
            && body.get("restart").is_some_and(V::is_boolean)
            && body.get("force").is_none_or(V::is_boolean)
    } else {
        body.len() == 4
            && [
                "confirmationId",
                "confirmationPhrase",
                "idempotencyKey",
                "expectedBinding",
            ]
            .iter()
            .all(|key| {
                body.get(*key).is_some_and(|v| {
                    v.as_str().is_some_and(|s| {
                        !s.is_empty()
                            && s.len() <= 256
                            && s.bytes().all(|c| c.is_ascii_graphic() || c == b' ')
                    })
                })
            })
            && hex(body["confirmationId"].as_str().unwrap_or_default(), 32)
            && hex(body["expectedBinding"].as_str().unwrap_or_default(), 64)
            && (8..=128).contains(&body["idempotencyKey"].as_str().unwrap_or_default().len())
    }
}
struct Plan {
    id: String,
    actor: String,
    native: String,
    phrase: String,
    generation: u64,
    epoch: u64,
    force: bool,
    restart: bool,
    deadline: Instant,
}
#[derive(Default)]
pub struct Managed {
    plans: BTreeMap<String, Plan>,
}
impl Managed {
    pub fn handle_checked(
        &mut self,
        rt: &mut Runtime,
        q: &Query,
        actor: &[u8; 32],
        authorize: &dyn Fn() -> bool,
    ) -> Result<Reply> {
        if !authorize() {
            return Ok((403, json!({"error":"permission_denied"})));
        }
        let Some((action, Some(id))) = route(q) else {
            return Ok(denied("invalid_service_id"));
        };
        if q.role != Role::Admin {
            return Ok((403, json!({"error":"permission_denied"})));
        }
        if !valid(&q.body, action) {
            return Ok((400, json!({"error":"invalid_body"})));
        }
        if !rt.inventory.services.contains_key(&id) {
            return Ok((404, json!({"error":"unknown_service"})));
        }
        let actor = hash(&json!([q.binding, actor]));
        self.plans.retain(|_, p| p.deadline > Instant::now());
        if action == "preview" {
            if self.plans.len() >= 64 {
                return Ok((429, json!({"error":"confirmation_capacity"})));
            }
            let force = q.body["force"] == true;
            let restart = q.body["restart"] == true;
            let Ok(native) = rt.managed_update_binding(&id, force, restart) else {
                return Ok(denied("managed_preflight_failed"));
            };
            let mut nonce = [0u8; 16];
            getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("entropy"))?;
            let key = format!("{:032x}", u128::from_be_bytes(nonce));
            let phrase = format!("confirm managed update {id} {key}");
            let mut effects = vec!["stop_owned_target", "install_verified_candidate"];
            if restart {
                effects.push("start_verified_target");
            }
            effects.push("restore_verified_prior_if_needed");
            if restart {
                effects.push("restart_verified_prior_if_needed");
            }
            let result = json!({"serviceId":id,"targets":[id],"effects":effects,"force":force,"restart":restart,"confirmation":{"id":key,"phrase":phrase,"expectedBinding":native,"expiresAt":(chrono::Utc::now()+chrono::Duration::seconds(120)).to_rfc3339()}});
            self.plans.insert(
                key,
                Plan {
                    id,
                    actor,
                    native,
                    phrase,
                    generation: rt.revision(),
                    epoch: q.epoch,
                    force,
                    restart,
                    deadline: Instant::now() + Duration::from_secs(120),
                },
            );
            return Ok((200, result));
        }
        let b = &q.body;
        let key = hash(&json!(["managed-update", actor, b["idempotencyKey"]]));
        let request = hash(&json!([
            id,
            actor,
            b["confirmationId"],
            b["confirmationPhrase"],
            b["expectedBinding"]
        ]));
        match rt.managed_request_result(&key, &id, &request) {
            Ok(Some(result)) => return Ok((200, json!({"replayed":true,"result":result}))),
            Err(_) => return Ok(denied("managed_replay_unavailable")),
            _ => (),
        }
        let confirmation = b["confirmationId"].as_str().unwrap();
        let Some(plan) = self.plans.get(confirmation) else {
            return Ok(denied("confirmation_required"));
        };
        if plan.actor != actor
            || plan.id != id
            || plan.phrase != b["confirmationPhrase"]
            || plan.native != b["expectedBinding"]
            || plan.epoch != q.epoch
            || plan.generation != rt.revision()
        {
            return Ok(denied("confirmation_conflict"));
        }
        let plan = self.plans.remove(confirmation).unwrap();
        match rt.apply_managed_update_checked(
            plan.generation,
            &key,
            &id,
            &plan.native,
            &request,
            ManagedUpdateOptions {
                force: plan.force,
                restart: plan.restart,
            },
            authorize,
        ) {
            Ok(result) => Ok((200, json!({"replayed":false,"result":result}))),
            Err(_) => Ok(denied("managed_update_unavailable")),
        }
    }
}
