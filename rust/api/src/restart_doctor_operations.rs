//! Actor-bound restart Doctor plans and the single retained asynchronous native owner.
use super::{Query, Role, Runtime, browser};
use anyhow::{Context, Result, ensure};
use lasso_api::restart_doctor::{self as doctor, Kind};
use lasso_native::runtime::{RestartDoctorClaim, RestartDoctorResult, RestartDoctorRun};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
type Reply = (u16, V);
pub struct Authorization {
    pub admin: [u8; 32],
    pub sessions: Arc<browser::Sessions>,
}
impl Authorization {
    pub(crate) fn allows(&self, actor: &[u8; 32]) -> bool {
        bool::from(self.admin.ct_eq(actor)) || self.sessions.role(actor) == Some(Role::Admin)
    }
}
fn digest(value: &impl serde::Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}
fn scope(q: &Query, actor: &[u8; 32]) -> Result<String> {
    digest(&("restart-doctor-actor-v1", &q.binding, actor))
}
fn nonce() -> Result<String> {
    let mut value = [0; 16];
    getrandom::fill(&mut value).map_err(|_| anyhow::anyhow!("entropy unavailable"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(value)))
}
fn stamp(seconds: i64) -> String {
    (chrono::Utc::now() + chrono::TimeDelta::seconds(seconds))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn reject(code: u16, name: &str) -> Reply {
    (code, json!({"error":name,"code":name}))
}
fn envelope(q: &Query, data: V) -> Reply {
    (
        200,
        json!({"contractVersion":"service-lasso-operator.v2","requestId":q.request_id,"generatedAt":stamp(0),"data":data}),
    )
}
struct Plan {
    scope: String,
    id: String,
    definition: String,
    binding: String,
    generation: u64,
    epoch: u64,
    confirmation: String,
    phrase: String,
    deadline: Instant,
    expires_at: String,
}
struct Active {
    scope: String,
    actor: [u8; 32],
    epoch: u64,
    run: RestartDoctorRun,
}
#[derive(Default)]
pub struct Restarts {
    plans: BTreeMap<String, Plan>,
    active: Option<Active>,
}
impl Restarts {
    pub fn active(&self) -> bool {
        self.active.is_some()
    }
    pub fn tick(
        &mut self,
        runtime: &mut Runtime,
        epoch: u64,
        admitted: bool,
        auth: &Authorization,
    ) -> Result<()> {
        let Some(active) = self.active.as_mut() else {
            return Ok(());
        };
        if !admitted || active.epoch != epoch || !auth.allows(&active.actor) {
            active.run.request_cancel();
        }
        match runtime.poll_restart_doctor(&mut active.run, epoch, &|| {
            admitted && auth.allows(&active.actor)
        }) {
            Ok(Some(result)) => {
                ensure!(
                    runtime
                        .restart_doctor_operation(&active.scope, &result.operation_id)?
                        .is_some_and(|r| r.status == result.status),
                    "uncommitted doctor result"
                );
                self.active = None;
            }
            Ok(None) => (),
            Err(error) => {
                self.active = None;
                return Err(error);
            }
        }
        Ok(())
    }
    pub fn shutdown(
        &mut self,
        runtime: &mut Runtime,
        epoch: u64,
        auth: &Authorization,
    ) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(5);
        while self.active.is_some() {
            self.tick(runtime, epoch, false, auth)?;
            ensure!(Instant::now() < until, "doctor cleanup unconfirmed");
            if self.active.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    }
    pub fn handle(
        &mut self,
        runtime: &mut Runtime,
        q: &Query,
        body: &V,
        actor: &[u8; 32],
        auth: &Authorization,
    ) -> Result<Reply> {
        let Some((id, kind)) = doctor::select(&q.method, &q.target, body) else {
            return Ok(reject(400, "invalid_request"));
        };
        if q.role != Role::Admin {
            return Ok(reject(403, "permission_denied"));
        }
        if !doctor::valid_body(body, kind) {
            return Ok(reject(400, "invalid_request"));
        }
        ensure!(runtime.revision() == q.revision, "stale doctor request");
        let scope = scope(q, actor)?;
        if matches!(kind, Kind::Read | Kind::Cancel) {
            let Some(record) = runtime.restart_doctor_operation(&scope, &id)? else {
                return Ok(reject(404, "not_found"));
            };
            if kind == Kind::Cancel {
                return Ok(reject(409, "cancellation_unavailable"));
            }
            return Ok(envelope(
                q,
                json!({"operation":doctor::operation(&record)?}),
            ));
        }
        if kind == Kind::Preview {
            if body["definitionRevision"] != q.digest || body["expectedRevision"] != q.digest {
                return Ok(reject(409, "revision_conflict"));
            }
            let Some(binding) = q.body["restartDoctorSource"]["commitment"].as_str() else {
                return Ok(reject(422, "dependency_blocked"));
            };
            self.plans.retain(|_, plan| plan.deadline > Instant::now());
            if self.plans.len() >= 64 {
                return Ok(reject(503, "plan_capacity"));
            }
            let plan_id = format!("restart-doctor-plan-{}", nonce()?);
            let confirmation = format!("restart-doctor-confirm-{}", nonce()?);
            let phrase = format!("confirm service-restart {}", nonce()?);
            let expires = stamp(120);
            let preview = json!({"planId":plan_id,"serviceId":id,"actionId":doctor::ACTION,"definitionRevision":q.digest,"expectedRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":[id],"effects":["restart_runtime"],"availability":{"supported":true,"available":true,"reasonCode":null},"confirmation":{"required":true,"id":confirmation,"phraseKey":phrase,"expiresAt":expires},"expiresAt":expires});
            self.plans.insert(
                plan_id,
                Plan {
                    scope,
                    id,
                    definition: q.digest.clone(),
                    binding: binding.into(),
                    generation: q.revision,
                    epoch: q.epoch,
                    confirmation,
                    phrase,
                    deadline: Instant::now() + Duration::from_secs(120),
                    expires_at: expires,
                },
            );
            return Ok(envelope(q, preview));
        }
        let key = digest(&(
            "restart-doctor-idempotency-v1",
            &scope,
            &body["idempotencyKey"],
        ))?;
        let sorted: BTreeMap<_, _> = body.as_object().unwrap().iter().collect();
        let request = digest(&("restart-doctor-request-v1", &scope, &id, sorted))?;
        let previous = match runtime.restart_doctor_result(&key, &scope, &request) {
            Ok(previous) => previous,
            Err(_) => return Ok(reject(409, "idempotency_conflict")),
        };
        if let Some(record) = previous {
            if record.service_id != id {
                return Ok(reject(409, "idempotency_conflict"));
            }
            if record.status == "unknown_after_crash" {
                return Ok(reject(503, "operation_uncertain"));
            }
            return Ok(envelope(
                q,
                json!({"kind":"accepted","operation":doctor::operation(&record)?}),
            ));
        }
        let plan_id = body["planId"].as_str().unwrap();
        let Some(plan) = self.plans.get(plan_id) else {
            return Ok(reject(409, "confirmation_required"));
        };
        if plan.scope != scope
            || plan.id != id
            || plan.generation != q.revision
            || plan.epoch != q.epoch
            || plan.definition != q.digest
            || body["expectedRevision"] != plan.definition
            || body["confirmationId"] != plan.confirmation
            || body["confirmationResponse"] != plan.phrase
            || plan.deadline <= Instant::now()
        {
            return Ok(reject(409, "binding_stale"));
        }
        if self.active.is_some() {
            return Ok(reject(409, "doctor_busy"));
        }
        let claim = RestartDoctorClaim {
            plan_id: plan_id.into(),
            operation_id: format!("restart-doctor-operation-{}", nonce()?),
            definition_revision: q.digest.clone(),
            generation: q.revision,
            epoch: q.epoch,
            expires_at: plan.expires_at.clone(),
        };
        let run = match runtime.begin_restart_doctor(
            &id,
            &plan.binding,
            &key,
            &scope,
            &request,
            claim,
            &|| auth.allows(actor),
        ) {
            Ok(run) => run,
            Err(_) => return Ok(reject(409, "doctor_rejected")),
        };
        self.plans.remove(plan_id);
        self.active = Some(Active {
            scope: scope.clone(),
            actor: *actor,
            epoch: q.epoch,
            run,
        });
        let record: RestartDoctorResult = runtime
            .restart_doctor_result(&key, &scope, &request)?
            .context("doctor intent missing")?;
        Ok(envelope(
            q,
            json!({"kind":"accepted","operation":doctor::operation(&record)?}),
        ))
    }
}
