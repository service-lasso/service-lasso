//! Gateway-owned, opt-in workflow execution. No manifest command interpreter.
use crate::{Decision, Query, Role};
use anyhow::Result;
use lasso_native::{
    manifest::Inventory,
    runtime::{Request, Runtime},
};
use lasso_workflows::{
    PlanError, PlannedAction,
    automation::{ActionExecutor, ConcurrencyPolicy, Engine, FailurePolicy, Policy, Run, Schedule},
};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};

fn denied(code: &str) -> PlanError {
    PlanError {
        code: code.into(),
        message: code.into(),
    }
}
fn failure(code: &str) -> (u16, V) {
    (409, json!({"ok":false,"error":code,"code":code}))
}
fn now() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
}
fn parts(target: &str) -> Vec<&str> {
    target.split('/').collect()
}
/// Both the untrusted policy child and custody owner classify the same fixed routes.
pub fn route(q: &Query) -> bool {
    let p = parts(&q.target);
    !q.target.contains('?')
        && (q.target.starts_with("/api/native/v3/workflows/")
            || ((p.len() == 5 && p[1] == "api" && p[2] == "services" && p[4] == "actions")
                || (p.len() == 7
                    && p[1] == "api"
                    && p[2] == "services"
                    && p[4] == "actions"
                    && p[6] == "runs")
                || (p.len() == 6 && p[1..4] == ["api", "workflows", "runs"] && p[5] == "cancel")))
}
fn view(run: &Run) -> V {
    json!({"runId":run.id,"serviceId":run.service["manifest"]["id"],"actionId":run.action_id,"status":run.status,
        "dueAtMs":run.due_at_ms,"error":run.error,"scheduleError":run.schedule_error,
        "metadata":{"source":run.service["source"],"actor":"local-admin-token","scheduleId":run.service["scheduleId"],"workflowId":run.service["workflowId"]},
        "tasks":run.tasks.iter().map(|t|json!({"actionId":t.action_id,"status":t.status,"error":t.error})).collect::<Vec<_>>()})
}
fn check_tree(plan: &PlannedAction, service: &V) -> lasso_workflows::Result<()> {
    let action = &service["manifest"]["actions"][&plan.action_id];
    if !lasso_native::runtime::supported_run_permissions(action.get("permissions")) {
        return Err(denied("unsupported_permission"));
    }
    if action["manualOnly"] == true && service["source"] != "manual" {
        return Err(denied("manual_only_action"));
    }
    if action.get("retrySafe").is_some_and(|v| !v.is_boolean())
        || action.get("manualOnly").is_some_and(|v| !v.is_boolean())
        || action
            .get("requiresConfirmation")
            .is_some_and(|v| !v.is_boolean())
    {
        return Err(denied("invalid_action"));
    }
    if !plan.steps.is_empty() {
        if action["mode"] != "workflow" {
            return Err(denied("unsupported_action"));
        }
        for step in &plan.steps {
            check_tree(&step.action, service)?;
        }
    } else if action["mode"] != "built-in"
        || !matches!(
            action["nativeAction"].as_str(),
            Some("start" | "stop" | "restart")
        )
        || !plan.parameters.as_object().is_some_and(|o| o.is_empty())
    {
        return Err(denied("unsupported_action"));
    }
    // Unknown executable inputs and policy features never become ambient authority.
    if [
        "command",
        "commandline",
        "args",
        "cwd",
        "env",
        "timeoutSeconds",
    ]
    .iter()
    .any(|k| action.get(*k).is_some())
        || action
            .get("requiredState")
            .is_some_and(|v| !matches!(v.as_str(), Some("any" | "running" | "stopped")))
    {
        return Err(denied("unsupported_action"));
    }
    Ok(())
}
fn declared_schedule(
    service: &V,
    action: &str,
    body: &V,
) -> lasso_workflows::Result<(Schedule, u64, Option<Policy>)> {
    if service["source"] == "manual" || service["source"] == "dagu" {
        return Ok((Schedule::Once, 0, None));
    }
    let id = body["scheduleId"]
        .as_str()
        .filter(|v| identifier(v))
        .ok_or_else(|| denied("scheduled_metadata_required"))?;
    let manifest = &service["manifest"];
    let expected = format!(
        "{}.{}.{}",
        manifest["id"].as_str().unwrap_or(""),
        action,
        id
    );
    if body["workflowId"] != expected {
        return Err(denied("scheduled_metadata_required"));
    }
    let declaration = &manifest["actions"][action]["schedules"][id];
    if !declaration.is_object() {
        return Err(denied("unknown_action_schedule"));
    }
    if declaration["enabled"] == false {
        return Err(denied("disabled_schedule"));
    }
    if declaration.get("enabled").is_some_and(|v| !v.is_boolean()) {
        return Err(denied("unsupported_schedule"));
    }
    let policy = Some(Policy {
        concurrency_policy: match declaration
            .get("concurrencyPolicy")
            .and_then(V::as_str)
            .unwrap_or("skip-if-running")
        {
            "skip-if-running" => ConcurrencyPolicy::SkipIfRunning,
            "allow-parallel" => ConcurrencyPolicy::AllowParallel,
            _ => return Err(denied("unsupported_schedule")),
        },
        failure_policy: match declaration
            .get("failurePolicy")
            .and_then(V::as_str)
            .unwrap_or("record")
        {
            "record" => FailurePolicy::Record,
            "retry" => FailurePolicy::Retry,
            "disable-schedule" => FailurePolicy::DisableSchedule,
            _ => return Err(denied("unsupported_schedule")),
        },
    });
    if ["concurrencyPolicy", "failurePolicy"]
        .iter()
        .any(|key| declaration.get(*key).is_some_and(|v| !v.is_string()))
    {
        return Err(denied("unsupported_schedule"));
    }
    let empty = json!({});
    if body.get("params").unwrap_or(&empty) != declaration.get("parameters").unwrap_or(&empty) {
        return Err(denied("schedule_parameter_mismatch"));
    }
    let cron = declaration["cron"]
        .as_str()
        .ok_or_else(|| denied("unsupported_schedule"))?;
    if declaration.get("timezone").is_some_and(|v| !v.is_string()) {
        return Err(denied("unsupported_schedule"));
    }
    let timezone = declaration["timezone"].as_str().unwrap_or("UTC");
    let schedule = Schedule::Cron {
        expression: cron.into(),
        timezone: timezone.into(),
    };
    let unit = if cron.split_whitespace().count() == 6 {
        1_000
    } else {
        60_000
    };
    let floor = now() / unit * unit;
    let mut due = schedule
        .next_after(floor.saturating_sub(1))?
        .ok_or_else(|| denied("unsupported_schedule"))?;
    // Keep the initial catch-up slot for the previously admitted UTC subset.
    let fields: Vec<_> = cron.split_whitespace().collect();
    if timezone == "UTC" && fields.len() == 5 && fields[1..] == ["*", "*", "*", "*"] {
        let minutes = if fields[0] == "*" {
            Some(1)
        } else {
            fields[0]
                .strip_prefix("*/")
                .and_then(|v| v.parse::<u64>().ok())
        };
        if let Some(minutes) = minutes.filter(|v| *v > 0 && *v <= 60 && 60 % *v == 0) {
            let interval = minutes * 60_000;
            due = now() / interval * interval;
        }
    }
    Ok((schedule, due, policy))
}

mod cooperative;
pub struct Scheduled {
    cursor: usize,
    engine: Engine,
}
impl Scheduled {
    pub fn open(rt: &Runtime) -> Result<Self> {
        let directory = rt
            .workspace_root()
            .join(".service-lasso/native-state/workflows");
        let admit = |engine: &Engine| {
            Self::coverage_for(engine)
                .and_then(|c| rt.verify_coverage(&c))
                .map_err(|_| denied("workflow coverage mismatch"))
        };
        let engine = if rt.has_workflow_coverage() || directory.join("ledger.json").exists() {
            Engine::open_existing_checked(&directory, admit)
        } else {
            Engine::open_checked(&directory, admit)
        }
        .map_err(|e| anyhow::anyhow!("{}", e.code))?;
        Ok(Self { engine, cursor: 0 })
    }
    pub fn handle(&mut self, rt: &mut Runtime, q: &Query, key: Option<&str>) -> (u16, V) {
        if q.target.starts_with("/api/native/v3/workflows/") {
            return self.cooperative(rt, q, key, &q.body);
        }
        if q.role != Role::Admin {
            return (403, json!({"error":"permission_denied"}));
        }
        if !route(q) {
            return (404, json!({"error":"unknown_route"}));
        }
        let p = parts(&q.target);
        if p.len() == 6 {
            if q.method != "POST" {
                return (405, json!({"error":"method_not_allowed"}));
            }
            if q.body != json!({"confirm":true}) {
                return failure("confirmation_required");
            }
            if !self.engine.runs().iter().any(|r| {
                r.binding().is_none() && r.id == p[4] && r.service["ownerBinding"] == q.binding
            }) {
                return (404, json!({"error":"unknown_run"}));
            }
            return match self.engine.cancel(p[4]) {
                Ok(()) => (200, json!({"ok":true,"runId":p[4]})),
                Err(e) => failure(&e.code),
            };
        }
        let id = p[3].replace("%40", "@");
        let Some(manifest) = rt.inventory.services.get(&id) else {
            return (404, json!({"error":"unknown_service"}));
        };
        let action = if p.len() == 7 { Some(p[5]) } else { None };
        if q.method == "GET" {
            return (
                200,
                json!({"serviceId":id,"actionId":action,"runs":self.engine.runs().iter().filter(|r|r.binding().is_none() && r.service["manifest"]["id"]==id && r.service["ownerBinding"]==q.binding && action.is_none_or(|a|a==r.action_id)).map(view).collect::<Vec<_>>()}),
            );
        }
        if q.method != "POST" || action.is_none() {
            return (405, json!({"error":"method_not_allowed"}));
        }
        let action = action.unwrap();
        if !identifier(action) || !manifest["actions"][action].is_object() {
            return (404, json!({"error":"unknown_action"}));
        }
        if q.body["confirm"] != true {
            return failure("confirmation_required");
        }
        let Some(key) = key else {
            return failure("idempotency_key_required");
        };
        if !q.body.is_object()
            || q.body.as_object().unwrap().keys().any(|k| {
                ![
                    "confirm",
                    "source",
                    "params",
                    "payload",
                    "workflowId",
                    "scheduleId",
                ]
                .contains(&k.as_str())
            })
        {
            return failure("unsupported_request");
        }
        let source = q.body["source"].as_str().unwrap_or("manual");
        if !matches!(source, "manual" | "scheduler" | "dagu")
            || (q.body.get("source").is_some() && !q.body["source"].is_string())
        {
            return failure("unsupported_source");
        }
        if source == "dagu"
            && let Err((status, code)) = crate::dagu::admit(&manifest["actions"][action], &q.body)
        {
            return (status, json!({"ok":false,"error":code,"code":code}));
        }
        if ["workflowId", "scheduleId"].iter().any(|k| {
            q.body
                .get(*k)
                .is_some_and(|v| !v.as_str().is_some_and(identifier))
        }) {
            return failure("invalid_workflow_identity");
        }
        let empty = json!({});
        let params = q.body.get("params").unwrap_or(&empty);
        // Lifecycle capabilities have no payload-bearing process inputs.
        if q.body.get("payload").is_some_and(|v| v != &empty) {
            return failure("unsupported_payload");
        }
        let service = json!({"manifest":manifest,"ownerBinding":q.binding,"source":source,"scheduleId":q.body["scheduleId"],"workflowId":q.body["workflowId"]});
        let result = (|| {
            let plan = lasso_workflows::plan_action(&service, action, params)?;
            check_tree(&plan, &service)?;
            let (schedule, mut due, mut policy) = declared_schedule(&service, action, &q.body)?;
            // A declared schedule has one admitted family, regardless of client
            // retries with fresh HTTP idempotency keys.
            let schedule_key = format!(
                "{:x}",
                Sha256::digest(format!(
                    "{}:{}:{}:{}",
                    q.binding, id, action, q.body["scheduleId"]
                ))
            );
            let key = if source == "scheduler" {
                schedule_key.as_str()
            } else {
                key
            };
            if let Some(old) = self.engine.runs().iter().find(|r| r.key == key) {
                due = old.due_at_ms;
                // Historical v1 families keep their exact old fingerprint and
                // serial catch-up semantics when the declaration is unchanged.
                if old.policy.is_none()
                    && policy
                        == Some(Policy {
                            concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
                            failure_policy: FailurePolicy::Record,
                        })
                {
                    policy = None;
                }
            }
            let run = if let Some(policy) = policy {
                self.engine
                    .submit_with_policy(key, &service, action, params, due, schedule, policy)?
            } else {
                self.engine
                    .submit(key, &service, action, params, due, schedule)?
            };
            Ok::<_, PlanError>(run)
        })();
        match result {
            Ok(id) => {
                let run = self.engine.runs().iter().find(|r| r.id == id).unwrap();
                (
                    200,
                    json!({"ok":true,"serviceId":manifest["id"],"actionId":action,"run":view(run)}),
                )
            }
            Err(e) => failure(&e.code),
        }
    }
    pub fn tick(
        &mut self,
        rt: &mut Runtime,
        binding: &str,
        decide: impl FnMut(&Query) -> Result<Decision>,
    ) -> Result<()> {
        cooperative::tick(self, rt, binding)?;
        let mut executor = Native {
            rt,
            binding,
            decide,
        };
        self.engine
            .tick(now(), &mut executor)
            .map_err(|e| anyhow::anyhow!("{}", e.code))?;
        Ok(())
    }
}
struct Native<'a, F> {
    rt: &'a mut Runtime,
    binding: &'a str,
    decide: F,
}
impl<F: FnMut(&Query) -> Result<Decision>> ActionExecutor for Native<'_, F> {
    fn authorize(&mut self, service: &V, action: &str, params: &V) -> lasso_workflows::Result<()> {
        let id = service["manifest"]["id"]
            .as_str()
            .ok_or_else(|| denied("unknown_service"))?;
        let current = Inventory::load(&self.rt.inventory.root)
            .map_err(|_| denied("definition_unavailable"))?;
        if service["ownerBinding"] != self.binding
            || current.services.get(id) != Some(&service["manifest"])
            || self.rt.inventory.services.get(id) != Some(&service["manifest"])
        {
            return Err(denied("workflow_authority_changed"));
        }
        let plan = lasso_workflows::plan_action(service, action, params)?;
        check_tree(&plan, service)
    }
    fn retry_safe_failure(
        &mut self,
        _service: &V,
        _action: &str,
        _params: &V,
        failure: &PlanError,
    ) -> bool {
        // Only this pre-dispatch state refusal proves there was no effect.
        failure.code == "action_state_rejected"
    }
    fn execute(
        &mut self,
        service: &V,
        action: &str,
        parameters: &V,
    ) -> lasso_workflows::Result<()> {
        let id = service["manifest"]["id"].as_str().unwrap();
        let definition = &service["manifest"]["actions"][action];
        let state = definition["requiredState"].as_str().unwrap_or("any");
        if (state == "running" && !self.rt.running(id))
            || (state == "stopped" && self.rt.running(id))
        {
            return Err(denied("action_state_rejected"));
        }
        let verb = definition["nativeAction"]
            .as_str()
            .ok_or_else(|| denied("unsupported_action"))?;
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|_| denied("entropy_unavailable"))?;
        let request_id = format!("{:032x}", u128::from_be_bytes(nonce));
        let q = Query {
            epoch: 1,
            revision: self.rt.revision(),
            request_id: request_id.clone(),
            role: Role::Admin,
            method: "POST".into(),
            target: format!("/api/services/{id}/{verb}"),
            body: json!({"confirm":true}),
            services: vec![json!({"id":id})],
            audit: vec![],
            digest: self.rt.inventory.digest.clone(),
            binding: self.binding.into(),
        };
        let decision = (self.decide)(&q).map_err(|_| denied("policy_unavailable"))?;
        if decision.status != 200 || decision.effect != q.effect() || decision.effect.is_none() {
            return Err(denied("permission_denied"));
        }
        // Authorization before the durable claim does not grant permission
        // to a definition revoked while saving or waiting on the policy child.
        self.authorize(service, action, parameters)?;
        let result = self.rt.dispatch(Request {
            action: verb.into(),
            generation: Some(q.revision),
            service_id: Some(id.into()),
            offline: false,
        });
        self.rt
            .record_effect(id, verb, &request_id, result.is_ok())
            .map_err(|_| denied("audit_unavailable"))?;
        result.map(|_| ()).map_err(|_| denied("lifecycle_rejected"))
    }
}
/// Matches the gateway's private, workspace-and-credential-bound Admin projection.
pub fn owner_binding(binding: &str) -> String {
    format!(
        "slrc_{:x}",
        Sha256::digest(format!("{binding}:{:?}", Role::Admin))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn service() -> V {
        json!({"manifest":{"id":"demo","actions":{
            "start":{"mode":"built-in","nativeAction":"start"},
            "command":{"mode":"command","command":"never-run"},
            "workflow":{"mode":"workflow","steps":[{"id":"leaf","actionId":"start"}],
              "schedules":{"minute":{"cron":"* * * * *"},"invalid":{"cron":"*/0 * * * *"}}}
        }},"source":"manual"})
    }
    #[test]
    fn command_policy_and_parameter_inputs_fail_before_effects() {
        let mut s = service();
        for (action, params, expected) in [
            ("command", json!({}), "unsupported_action"),
            ("start", json!({"argv":["unsafe"]}), "unsupported_action"),
        ] {
            let p = lasso_workflows::plan_action(&s, action, &params).unwrap();
            assert_eq!(check_tree(&p, &s).unwrap_err().code, expected);
        }
        let p = lasso_workflows::plan_action(&s, "workflow", &json!({})).unwrap();
        check_tree(&p, &s).unwrap();
        s["manifest"]["actions"]["start"]["permissions"] = json!(["ungranted"]);
        assert_eq!(
            check_tree(&p, &s).unwrap_err().code,
            "unsupported_permission"
        );
    }
    #[test]
    fn schedule_identity_timezone_and_policy_are_declaration_bound() {
        let mut s = service();
        s["source"] = json!("scheduler");
        let body = json!({"workflowId":"demo.workflow.minute","scheduleId":"minute"});
        let (schedule, due, _) = declared_schedule(&s, "workflow", &body).unwrap();
        assert!(matches!(schedule, Schedule::Cron { .. }));
        assert_eq!(due % 60_000, 0);
        let invalid = json!({"workflowId":"demo.workflow.invalid","scheduleId":"invalid"});
        assert_eq!(
            declared_schedule(&s, "workflow", &invalid)
                .unwrap_err()
                .code,
            "unsupported_schedule"
        );
        s["manifest"]["actions"]["workflow"]["schedules"]["minute"]["timezone"] = V::Null;
        assert_eq!(
            declared_schedule(&s, "workflow", &body).unwrap_err().code,
            "unsupported_schedule"
        );
        s["manifest"]["actions"]["workflow"]["schedules"]["minute"]["timezone"] = json!("UTC");
        s["manifest"]["actions"]["workflow"]["schedules"]["minute"]["concurrencyPolicy"] =
            json!("unknown-policy");
        assert_eq!(
            declared_schedule(&s, "workflow", &body).unwrap_err().code,
            "unsupported_schedule"
        );
    }
}
