//! Version-three execution. The engine stores identities, never child handles.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub epoch: String,
    pub owner: String,
}
impl Binding {
    fn valid(&self) -> bool {
        [&self.epoch, &self.owner].iter().all(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    }
}
impl Run {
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
pub(super) fn validate_bindings(l: &Ledger) -> Result<()> {
    let epoch = l.runs.iter().find_map(Run::binding).map(|b| &b.epoch);
    let invalid = || error("workflow_storage", "invalid cooperative state");
    if (l.version == 3) != epoch.is_some() {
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
    for (idx, r) in l.runs.iter().enumerate() {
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
        if !b.valid()
            || Some(&b.epoch) != epoch
            || r.id != format!("run-{}", idx + 1)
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
        self.submit_internal(
            key,
            service,
            action,
            &serde_json::json!({}),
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
        if self.ledger.version != 3 {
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
        let plan = plan_action(&r.service, &r.action_id, &r.parameters)?;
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
