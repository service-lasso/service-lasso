//! Version-three execution. The engine stores identities, never child handles.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub epoch: String,
    pub owner: String,
    // Old decoders deny unknown fields and cannot dispatch this new contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored: Option<StoredInput>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredInput {
    // Explicit null denotes an approved direct command without a payload.
    // Earlier readers require a string and must fail before dispatch.
    pub reference: Option<String>,
    pub binding: String,
}
impl Binding {
    fn valid(&self) -> bool {
        if let Some(reference) = self
            .stored
            .as_ref()
            .and_then(|input| input.reference.as_ref())
            && (reference.len() > 128
                || !reference
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                || !reference
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)))
        {
            return false;
        }
        [&self.epoch, &self.owner]
            .into_iter()
            .chain(self.stored.as_ref().map(|v| &v.binding))
            .all(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
    }
}
impl Run {
    pub fn is_family_root(&self) -> bool {
        self.id == self.origin
    }
    pub fn binding(&self) -> Option<&Binding> {
        self.cooperative.as_ref()
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Claim<'a> {
    pub binding: &'a Binding,
    pub run: &'a Run,
    pub task: usize,
    pub attempt: u8,
}
pub enum Observation {
    Pending,
    Succeeded,
    Failed { retry_safe: bool },
    Cancelled,
    Unknown,
}
/// Poll must never start an effect. Cancellation is intent until cleanup is confirmed.
pub trait CooperativeExecutor {
    fn authorize(&mut self, run: &Run, action: &PlannedAction) -> Result<()>;
    fn start(&mut self, claim: Claim<'_>) -> Observation;
    fn poll(&mut self, claim: Claim<'_>, cancel: bool) -> Observation;
}
/// Stored payloads are schema-checked against their private bytes by the
/// command owner. Empty params are not the payload. Only a direct command
/// can carry this binding; the planner never receives the stored object.
pub fn stored_plan(service: &Value, action: &str, params: &Value) -> Result<PlannedAction> {
    let declaration = &service["manifest"]["actions"][action];
    if params != &serde_json::json!({})
        || service["source"] != "scheduler"
        || !matches!(declaration["mode"].as_str(), Some("command" | "handler"))
        || declaration.get("steps").is_some()
        || declaration["payload"]["references"] != true
    {
        return Err(error(
            "unsupported_payload",
            "stored input requires a direct declared command",
        ));
    }
    Ok(PlannedAction {
        action_id: action.into(),
        parameters: params.clone(),
        steps: vec![],
        executable: false,
    })
}
/// The command owner checks payload requirements. For an absent payload,
/// preserve the original manifest for binding and validate only parameters here.
pub fn direct_plan(service: &Value, action: &str, params: &Value) -> Result<PlannedAction> {
    let declaration = &service["manifest"]["actions"][action];
    let schedule = service["scheduleId"]
        .as_str()
        .ok_or_else(|| error("invalid_workflow", "missing schedule"))?;
    let entry = &declaration["schedules"][schedule];
    if service["source"] != "scheduler"
        || !entry.is_object()
        || entry["enabled"] == false
        || entry.get("parameters").unwrap_or(&serde_json::json!({})) != params
        || !matches!(declaration["mode"].as_str(), Some("command" | "handler"))
        || declaration.get("steps").is_some()
        || declaration["payload"]["required"] == true
    {
        return Err(error("invalid_workflow", "invalid direct schedule"));
    }
    let mut planning = service.clone();
    if let Some(payload) = planning["manifest"]["actions"][action]["payload"].as_object_mut() {
        payload.remove("schema");
    }
    plan_action(&planning, action, params)
}
pub(super) fn bound_plan(
    service: &Value,
    action: &str,
    params: &Value,
    binding: Option<&Binding>,
) -> Result<PlannedAction> {
    if let Some(input) = binding.and_then(|b| b.stored.as_ref())
        && input.reference.is_none()
    {
        return direct_plan(service, action, params);
    } else if binding.is_some_and(|b| b.stored.is_some()) {
        return stored_plan(service, action, params);
    }
    plan_action(service, action, params)
}
pub(super) fn validate_bindings(l: &Ledger) -> Result<()> {
    let epoch = l.runs.iter().find_map(Run::binding).map(|b| &b.epoch);
    let invalid = || error("workflow_storage", "invalid cooperative state");
    if (l.version == 4) != epoch.is_some() {
        return Err(invalid());
    }
    if l.runs
        .iter()
        .any(|r| r.fingerprint.starts_with("[\"cooperative-v3\"") != r.cooperative.is_some())
    {
        return Err(invalid());
    }
    if epoch.is_none() {
        return Ok(());
    }
    let mut last = 0u64;
    for r in &l.runs {
        let n =
            r.id.strip_prefix("run-")
                .and_then(|x| x.parse::<u64>().ok())
                .ok_or_else(invalid)?;
        if n <= last || r.id != format!("run-{n}") || (l.retired.is_empty() && n != last + 1) {
            return Err(invalid());
        }
        last = n;
        let first = l
            .runs
            .iter()
            .find(|other| other.id == r.origin && other.origin == r.origin)
            .ok_or_else(invalid)?;
        if r.cooperative != first.cooperative {
            return Err(invalid());
        }
        let Some(b) = r.binding() else { continue };
        let running = r
            .tasks
            .iter()
            .filter(|t| t.status == Status::Running)
            .count();
        let fingerprint = serde_json::to_string(&(
            "cooperative-v3",
            b,
            &r.service,
            &r.action_id,
            &r.parameters,
            first.due_at_ms,
            &r.schedule,
            r.policy,
        ))
        .map_err(|_| invalid())?;
        if b.stored.is_some()
            && (r.service["source"] != "scheduler"
                || r.tasks.len() != 1
                || !matches!(
                    r.service["manifest"]["actions"][&r.action_id]["mode"].as_str(),
                    Some("command" | "handler")
                )
                || r.tasks[0].action_id != r.action_id
                || !r.service["scheduleId"].is_string()
                || !r.service["workflowId"].is_string())
        {
            return Err(invalid());
        }
        if !b.valid()
            || Some(&b.epoch) != epoch
            || r.fingerprint != fingerprint
            || first.fingerprint != fingerprint
            || !r
                .policy
                .is_some_and(|p| p.concurrency_policy == ConcurrencyPolicy::SkipIfRunning)
            || running > 1
            || running > 0 && r.status != Status::Running
            || r.tasks.iter().any(|t| {
                matches!(
                    t.status,
                    Status::Running | Status::Succeeded | Status::Failed
                ) && t.attempts == 0
            })
            || matches!(r.status, Status::Pending | Status::Running)
                && l.cancelled_families.contains(&r.origin)
                && r.tasks.iter().any(|t| t.status == Status::Pending)
        {
            return Err(invalid());
        }
    }
    Ok(())
}
fn authorize(run: &Run, p: &PlannedAction, e: &mut impl CooperativeExecutor) -> Result<()> {
    e.authorize(run, p)?;
    for step in &p.steps {
        authorize(run, &step.action, e)?;
    }
    Ok(())
}
impl Engine {
    pub fn cooperative_epoch(&self) -> Option<&str> {
        self.runs()
            .iter()
            .find_map(Run::binding)
            .map(|b| b.epoch.as_str())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn submit_cooperative(
        &mut self,
        key: &str,
        service: &Value,
        action: &str,
        due: u64,
        schedule: Schedule,
        policy: Policy,
        binding: Binding,
    ) -> Result<String> {
        if policy.concurrency_policy != ConcurrencyPolicy::SkipIfRunning
            || !binding.valid()
            || self.cooperative_epoch().is_some_and(|e| e != binding.epoch)
        {
            return Err(error("invalid_workflow", "invalid cooperative admission"));
        }
        let empty = serde_json::json!({});
        let params = if binding
            .stored
            .as_ref()
            .is_some_and(|input| input.reference.is_none())
        {
            let id = service["scheduleId"]
                .as_str()
                .ok_or_else(|| error("invalid_workflow", "missing schedule"))?;
            service["manifest"]["actions"][action]["schedules"][id]
                .get("parameters")
                .unwrap_or(&empty)
        } else {
            &empty
        };
        self.submit_internal(
            key,
            service,
            action,
            params,
            due,
            schedule,
            Some(policy),
            Some(binding),
        )
    }
    /// Caller retains the round-robin cursor. An idle poll needs no disk write.
    pub fn tick_cooperative(
        &mut self,
        now: u64,
        cursor: &mut usize,
        e: &mut impl CooperativeExecutor,
    ) -> Result<Option<String>> {
        if self.poisoned {
            return Err(error("workflow_storage", "reopen required"));
        }
        if self.ledger.version != 4 {
            return Ok(None);
        }
        self.schedule_next(now)?;
        self.skip_overlapping(now)?;
        let len = self.ledger.runs.len();
        let Some(i) = (0..len).map(|n| (*cursor % len + n) % len).find(|&i| {
            let r = &self.ledger.runs[i];
            r.binding().is_some()
                && matches!(r.status, Status::Running | Status::Pending)
                && (r.tasks.iter().any(|t| t.status == Status::Running)
                    || r.due_at_ms <= now
                        && r.tasks
                            .iter()
                            .find(|t| t.status == Status::Pending)
                            .is_some_and(|t| t.retry_at_ms.is_none_or(|due| due <= now)))
        }) else {
            return Ok(None);
        };
        *cursor = i + 1;
        let r = &self.ledger.runs[i];
        let id = r.id.clone();
        let active = r.tasks.iter().position(|t| t.status == Status::Running);
        let cancelled = self.ledger.cancelled_families.contains(&r.origin);
        let plan = bound_plan(&r.service, &r.action_id, &r.parameters, r.binding())?;
        let denied =
            authorize(r, &plan, e).is_err() || r.error.as_deref() == Some("authority_revoked");
        if denied && r.error.is_none() {
            self.ledger.runs[i].error = Some("authority_revoked".into());
            if active.is_some() {
                self.save()?;
            }
        }
        let r = &mut self.ledger.runs[i];
        if active.is_none() && (denied || cancelled) {
            r.status = if cancelled {
                Status::Cancelled
            } else {
                Status::Failed
            };
            for t in &mut r.tasks {
                if t.status == Status::Pending {
                    t.status = Status::Skipped;
                    t.retry_at_ms = None;
                }
            }
        } else {
            let mut selected = active;
            if active.is_none() {
                for j in 0..r.tasks.len() {
                    if r.tasks[j].status != Status::Pending {
                        continue;
                    }
                    if r.tasks[j]
                        .requires
                        .iter()
                        .any(|k| r.tasks[*k].status != Status::Succeeded)
                    {
                        r.tasks[j].status = Status::Skipped;
                        continue;
                    }
                    let t = &mut r.tasks[j];
                    if t.attempts >= 3 {
                        return Err(error("workflow_storage", "attempt exhausted"));
                    }
                    t.attempts += 1;
                    t.retry_at_ms = None;
                    t.status = Status::Running;
                    t.error = None;
                    r.status = Status::Running;
                    selected = Some(j);
                    break;
                }
                if selected.is_some() {
                    self.save()?;
                }
            }
            if let Some(j) = selected {
                let run = &self.ledger.runs[i];
                let claim = Claim {
                    binding: run.binding().unwrap(),
                    run,
                    task: j,
                    attempt: run.tasks[j].attempts,
                };
                self.poisoned = true;
                let result = if active.is_some() {
                    e.poll(claim, cancelled || denied)
                } else {
                    e.start(claim)
                };
                self.poisoned = false;
                let r = &mut self.ledger.runs[i];
                let t = &mut r.tasks[j];
                match result {
                    Observation::Pending => return Ok(Some(id)),
                    Observation::Unknown => {
                        t.status = Status::Failed;
                        t.error = Some("interrupted_effect".into());
                        r.status = Status::Failed;
                        r.error = t.error.clone();
                    }
                    Observation::Cancelled if cancelled || denied => {
                        t.status = Status::Cancelled;
                    }
                    Observation::Succeeded => t.status = Status::Succeeded,
                    other => {
                        t.status = Status::Failed;
                        t.error = Some("command_failed".into());
                        if matches!(other, Observation::Failed { retry_safe: true })
                            && !cancelled
                            && !denied
                            && t.attempts < 3
                            && r.policy
                                .is_some_and(|p| p.failure_policy == FailurePolicy::Retry)
                            && r.service["manifest"]["actions"][&t.action_id]["retrySafe"] == true
                            && let Some(due) = now.checked_add(60000)
                        {
                            t.status = Status::Pending;
                            t.retry_at_ms = Some(due);
                        }
                    }
                }
            }
            let r = &mut self.ledger.runs[i];
            if cancelled || denied || r.status == Status::Failed {
                for t in &mut r.tasks {
                    if t.status == Status::Pending {
                        t.status = Status::Skipped;
                        t.retry_at_ms = None;
                    }
                }
                if r.status != Status::Failed {
                    r.status = if cancelled {
                        Status::Cancelled
                    } else {
                        Status::Failed
                    };
                }
            } else if !r.tasks.iter().any(|t| t.status == Status::Pending) {
                r.status = if r.tasks.iter().all(|t| t.status == Status::Succeeded) {
                    Status::Succeeded
                } else {
                    Status::Failed
                };
            }
        }
        self.apply_failure_policy(i);
        self.save()?;
        self.schedule_next(now)?;
        Ok(Some(id))
    }
}
