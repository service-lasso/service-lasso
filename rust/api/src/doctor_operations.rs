//! Actor-bound doctor plans and the single retained asynchronous native owner.
use super::{Query, Role, Runtime, browser};
use anyhow::{Context, Result, ensure};
use lasso_api::doctor::{self, Kind};
use lasso_native::runtime::{DoctorClaim, DoctorResult, DoctorRun};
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
    pub(super) fn with_admin<T>(&self, actor: &[u8; 32], f: impl FnOnce() -> T) -> Option<T> {
        if bool::from(self.admin.ct_eq(actor)) {
            Some(f())
        } else {
            self.sessions.with_admin(actor, f)
        }
    }
    pub(super) fn allows(&self, actor: &[u8; 32]) -> bool {
        bool::from(self.admin.ct_eq(actor)) || self.sessions.role(actor) == Some(Role::Admin)
    }
}
fn digest(value: &impl serde::Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}
fn scope(q: &Query, actor: &[u8; 32]) -> Result<String> {
    digest(&("doctor-actor-v1", &q.binding, actor))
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
}
struct Active {
    key: String,
    scope: String,
    actor: [u8; 32],
    epoch: u64,
    run: DoctorRun,
}
#[derive(Default)]
pub struct Doctors {
    plans: BTreeMap<String, Plan>,
    active: Option<Active>,
}
impl Doctors {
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
        match runtime.poll_doctor(&mut active.run) {
            Ok(Some(result)) => {
                ensure!(
                    runtime
                        .doctor_result(&active.key, &active.scope)?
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
            let found = runtime.doctor_results(&scope)?.into_iter().find(|(_, r)| {
                r.claim
                    .as_ref()
                    .is_some_and(|claim| claim.operation_id == id)
            });
            let Some((key, record)) = found else {
                return Ok(reject(404, "not_found"));
            };
            if kind == Kind::Read {
                return Ok(envelope(
                    q,
                    json!({"operation":doctor::operation(&record)?}),
                ));
            }
            if let Some(active) = self
                .active
                .as_mut()
                .filter(|active| active.key == key && active.scope == scope)
            {
                active.run.request_cancel();
                return Ok(envelope(
                    q,
                    json!({"operationId":id,"actionId":doctor::ACTION,"status":"cancelling"}),
                ));
            }
            return Ok(envelope(
                q,
                json!({"operationId":id,"actionId":doctor::ACTION,"status":record.status}),
            ));
        }
        if kind == Kind::Preview {
            if body["definitionRevision"] != q.digest || body["expectedRevision"] != q.digest {
                return Ok(reject(409, "revision_conflict"));
            }
            let Some(binding) = q.body["doctorSource"]["commitment"].as_str() else {
                return Ok(reject(422, "dependency_blocked"));
            };
            self.plans.retain(|_, plan| plan.deadline > Instant::now());
            if self.plans.len() >= 64 {
                return Ok(reject(503, "plan_capacity"));
            }
            let plan_id = format!("doctor-plan-{}", nonce()?);
            let confirmation = format!("doctor-confirm-{}", nonce()?);
            let phrase = format!("confirm service-recovery-doctor {}", nonce()?);
            let expires = stamp(120);
            let preview = json!({"planId":plan_id,"serviceId":id,"actionId":doctor::ACTION,"definitionRevision":q.digest,"expectedRevision":q.digest,"generation":q.revision.to_string(),"modelEpoch":q.epoch.to_string(),"targets":[id],"effects":["run_recovery_doctor"],"availability":{"supported":true,"available":true,"reasonCode":null},"confirmation":{"required":true,"id":confirmation,"phraseKey":phrase,"expiresAt":expires},"expiresAt":expires});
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
                },
            );
            return Ok(envelope(q, preview));
        }
        let key = digest(&("doctor-idempotency-v1", &scope, &body["idempotencyKey"]))?;
        let sorted: BTreeMap<_, _> = body.as_object().unwrap().iter().collect();
        let request = digest(&("doctor-request-v1", &scope, &id, sorted))?;
        if let Some(record) = runtime.doctor_result(&key, &scope)? {
            if record.service_id != id
                || record
                    .claim
                    .as_ref()
                    .is_none_or(|claim| claim.request != request)
            {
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
        let claim = DoctorClaim {
            request,
            plan_id: plan_id.into(),
            operation_id: format!("doctor-operation-{}", nonce()?),
            correlation_id: q.request_id.clone(),
            definition_revision: q.digest.clone(),
            generation: q.revision,
            epoch: q.epoch,
            expires_at: stamp(86400),
        };
        let run = match runtime.begin_doctor_operation(
            q.revision,
            &id,
            &plan.binding,
            &key,
            &scope,
            claim,
        ) {
            Ok(run) => run,
            Err(_) => return Ok(reject(409, "doctor_rejected")),
        };
        self.plans.remove(plan_id);
        self.active = Some(Active {
            key: key.clone(),
            scope: scope.clone(),
            actor: *actor,
            epoch: q.epoch,
            run,
        });
        let record: DoctorResult = runtime
            .doctor_result(&key, &scope)?
            .context("doctor intent missing")?;
        Ok(envelope(
            q,
            json!({"kind":"accepted","operation":doctor::operation(&record)?}),
        ))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn expired_actual_doctor_plan_never_persists_intent_or_launches() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let catalog = root.path().join("catalog");
        std::fs::create_dir_all(catalog.join("svc")).unwrap();
        let program = std::path::Path::new("/usr/bin/true")
            .canonicalize()
            .unwrap();
        std::fs::write(catalog.join("svc/service.json"),json!({"id":"svc","name":"Fixture","executable":program,"doctor":{"enabled":true,"steps":[{"name":"check","command":program}]}}).to_string()).unwrap();
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"never launched").unwrap();
        let mut runtime = Runtime::open(&workspace, &catalog, &custodian).unwrap();
        let mut query = Query {
            epoch: 1,
            revision: runtime.revision(),
            request_id: "a".repeat(32),
            role: Role::Admin,
            method: "POST".into(),
            target: "/api/operator/v2/services/svc/preview".into(),
            body: json!({}),
            services: vec![json!({"id":"svc"})],
            audit: vec![],
            digest: runtime.inventory.digest.clone(),
            binding: "private-context".into(),
        };
        let body = json!({"actionId":doctor::ACTION,"expectedRevision":query.digest,"definitionRevision":query.digest});
        query.body = json!({"doctorRequest":doctor::shape(&body,Kind::Preview),"doctorSource":doctor::capture(&runtime,&query,"svc",Kind::Preview)});
        assert_eq!(query.decide().unwrap().status, 200);
        let mut owner = Doctors::default();
        let (code, preview) = owner.handle(&mut runtime, &query, &body, &[1; 32]).unwrap();
        assert_eq!(code, 200);
        let p = &preview["data"];
        owner
            .plans
            .get_mut(p["planId"].as_str().unwrap())
            .unwrap()
            .deadline = Instant::now() - Duration::from_secs(1);
        query.target = "/api/operator/v2/services/svc/execute".into();
        let body = json!({"planId":p["planId"],"expectedRevision":p["expectedRevision"],"idempotencyKey":"private-key","confirmationId":p["confirmation"]["id"],"confirmationResponse":p["confirmation"]["phraseKey"]});
        query.body = json!({"doctorRequest":doctor::shape(&body,Kind::Execute),"doctorSource":doctor::capture(&runtime,&query,"svc",Kind::Execute)});
        assert_eq!(
            owner
                .handle(&mut runtime, &query, &body, &[1; 32])
                .unwrap()
                .0,
            409
        );
        assert_eq!(runtime.revision(), query.revision);
        assert!(
            runtime
                .doctor_results(&scope(&query, &[1; 32]).unwrap())
                .unwrap()
                .is_empty()
        );
        assert!(owner.active.is_none());
        runtime.shutdown().unwrap();
    }
}
