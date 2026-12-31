//! Durable, cooperative managed execution. The caller supplies time and native policy.
use crate::{PlannedAction, Result, error, plan_action, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

mod cooperative;
pub use cooperative::*;
mod retention;
const LIMIT: usize = 1024;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|_| error("workflow_storage", "workflow ledger unavailable"))
}
/// Implementations must use reviewed native capabilities, enforce current permission,
/// confirmation and service state, and bound each call. Never interpret manifest commands.
pub trait ActionExecutor {
    fn authorize(&mut self, service: &Value, action_id: &str, parameters: &Value) -> Result<()>;
    fn execute(&mut self, service: &Value, action_id: &str, parameters: &Value) -> Result<()>;
    /// False unless the executor can prove no ambiguous effect occurred and
    /// repetition is safe. Manifest opt-in is independently required.
    fn retry_safe_failure(
        &mut self,
        _service: &Value,
        _action_id: &str,
        _parameters: &Value,
        _failure: &crate::PlanError,
    ) -> bool {
        false
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Skipped,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ConcurrencyPolicy {
    SkipIfRunning,
    AllowParallel,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FailurePolicy {
    Record,
    Retry,
    DisableSchedule,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    pub concurrency_policy: ConcurrencyPolicy,
    pub failure_policy: FailurePolicy,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Schedule {
    Once,
    Interval {
        every_ms: u64,
    },
    /// Five- or six-field calendar cron with an explicit embedded IANA timezone.
    Cron {
        expression: String,
        timezone: String,
    },
}
impl Schedule {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Once => Ok(()),
            Self::Interval { every_ms } if *every_ms > 0 => Ok(()),
            Self::Cron {
                expression,
                timezone,
            } => crate::calendar::validate(expression, timezone),
            _ => Err(error("unsupported_schedule", "invalid interval")),
        }
    }
    pub fn validate_due(&self, due_at_ms: u64) -> Result<()> {
        self.validate()?;
        if let Self::Cron {
            expression,
            timezone,
        } = self
            && !crate::calendar::matches(expression, timezone, due_at_ms)?
        {
            return Err(error(
                "unsupported_schedule",
                "first due time is not a calendar occurrence",
            ));
        }
        Ok(())
    }
    pub fn next_after(&self, after_ms: u64) -> Result<Option<u64>> {
        self.validate()?;
        match self {
            Self::Once => Ok(None),
            Self::Interval { every_ms } => after_ms
                .checked_add(*every_ms)
                .map(Some)
                .ok_or_else(|| error("schedule_overflow", "interval overflow")),
            Self::Cron {
                expression,
                timezone,
            } => crate::calendar::next(expression, timezone, after_ms).map(Some),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub action_id: String,
    pub parameters: Value,
    pub requires: Vec<usize>,
    pub status: Status,
    pub error: Option<String>,
    #[serde(default)]
    pub attempts: u8,
    #[serde(default)]
    pub retry_at_ms: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub key: String,
    pub service: Value,
    pub action_id: String,
    pub parameters: Value,
    pub due_at_ms: u64,
    pub schedule: Schedule,
    #[serde(default)]
    pub policy: Option<Policy>,
    pub status: Status,
    pub tasks: Vec<Task>,
    pub error: Option<String>,
    #[serde(default)]
    pub schedule_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cooperative: Option<Binding>,
    fingerprint: String,
    origin: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Ledger {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    retired: std::collections::BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    commitments: std::collections::BTreeMap<String, String>,
    version: u32,
    runs: Vec<Run>,
    #[serde(default)]
    cancelled_families: Vec<String>,
    #[serde(default)]
    disabled_families: Vec<String>,
    #[serde(default)]
    last_run: Option<String>,
}
fn physical(path: &Path) -> Result<()> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(error("workflow_storage", "redirected ledger path"));
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(error("workflow_storage", "ledger path unavailable")),
        }
    }
    Ok(())
}
fn bounded_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(64)
        .collect()
}
// Reserve more than the maximum growth of every task's status/error, each run's
// policy/scheduler error and a durable family cancellation tombstone. Codes are
// stored as bounded ASCII identifiers; executor messages never enter the ledger.
fn admitted_bytes(ledger: &Ledger, additions: &[Run]) -> Result<u64> {
    let base = serde_json::to_vec(ledger)
        .map_err(|_| error("workflow_storage", "ledger encoding"))?
        .len() as u64;
    let extra = additions
        .iter()
        .map(|r| serde_json::to_vec(r).map(|b| b.len() as u64 + 1))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| error("workflow_storage", "run encoding"))?
        .into_iter()
        .sum::<u64>();
    let reserve = ledger
        .runs
        .iter()
        .chain(additions)
        .map(|r| r.tasks.len() as u64 * 128 + 512)
        .sum::<u64>();
    Ok(base + extra + reserve)
}
fn private_file(path: &Path) -> Result<bool> {
    physical(path)?;
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file() {
                return Err(error(
                    "workflow_storage",
                    "ledger leaf must be a regular file",
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.mode() & 0o077 != 0 || meta.nlink() != 1 {
                    return Err(error(
                        "workflow_storage",
                        "ledger leaf must be private and unlinked",
                    ));
                }
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(error("workflow_storage", "ledger leaf unavailable")),
    }
}
fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}
fn validate(ledger: &Ledger) -> Result<()> {
    cooperative::validate_bindings(ledger)?;
    ledger.boundaries()?;
    if (ledger.version == 1 && !ledger.disabled_families.is_empty())
        || ledger.disabled_families.len() > LIMIT
    {
        return Err(error(
            "workflow_storage",
            "disabled-family state requires ledger version 2",
        ));
    }
    let mut disabled = std::collections::HashSet::new();
    for origin in &ledger.disabled_families {
        let first = ledger
            .runs
            .iter()
            .find(|r| &r.id == origin && &r.origin == origin);
        let consistent = first.is_some_and(|first| {
            first
                .policy
                .is_some_and(|p| p.failure_policy == FailurePolicy::DisableSchedule)
                && ledger.runs.iter().filter(|r| &r.origin == origin).all(|r| {
                    r.policy == first.policy
                        && !matches!(r.status, Status::Pending | Status::Running)
                })
                && ledger.runs.iter().any(|r| {
                    &r.origin == origin
                        && r.status == Status::Failed
                        && r.schedule_error.as_deref() == Some("schedule_disabled")
                })
        });
        if !disabled.insert(origin) || !consistent {
            return Err(error("workflow_storage", "inconsistent disabled family"));
        }
    }

    let mut ids = std::collections::HashSet::new();
    let mut keys = std::collections::HashSet::new();
    for run in &ledger.runs {
        if !ids.insert(&run.id) || !keys.insert(&run.key) || run.origin.is_empty() {
            return Err(error(
                "workflow_storage",
                "duplicate or invalid ledger identity",
            ));
        }
        if ledger.version == 1
            && (run.policy.is_some() || run.tasks.iter().any(|t| t.retry_at_ms.is_some()))
        {
            return Err(error(
                "workflow_storage",
                "policy state requires ledger version 2",
            ));
        }
        run.schedule.validate_due(run.due_at_ms)?;
        for task in &run.tasks {
            if task.attempts > 3
                || task.retry_at_ms.is_some_and(|due| {
                    task.status != Status::Pending
                        || task.attempts == 0
                        || task.attempts >= 3
                        || !run
                            .policy
                            .is_some_and(|p| p.failure_policy == FailurePolicy::Retry)
                        || run.service["manifest"]["actions"][&task.action_id]["retrySafe"] != true
                        || due < run.due_at_ms
                })
            {
                return Err(error("workflow_storage", "invalid retry state"));
            }
        }

        let plan =
            cooperative::bound_plan(&run.service, &run.action_id, &run.parameters, run.binding())?;
        let mut tasks = Vec::new();
        flatten(&plan, &[], &mut tasks);
        if tasks.len() != run.tasks.len()
            || tasks.iter().zip(&run.tasks).any(|(a, b)| {
                a.action_id != b.action_id
                    || a.parameters != b.parameters
                    || a.requires != b.requires
            })
        {
            return Err(error("workflow_storage", "ledger plan mismatch"));
        }
    }
    Ok(())
}
/// One engine owns a directory until dropped. A crashed owner's OS lease is released.
pub struct Engine {
    path: PathBuf,
    _lease: File,
    ledger: Ledger,
    poisoned: bool,
    saved_bytes: u64,
}
fn flatten(plan: &PlannedAction, guards: &[usize], tasks: &mut Vec<Task>) {
    if plan.steps.is_empty() {
        tasks.push(Task {
            action_id: plan.action_id.clone(),
            parameters: plan.parameters.clone(),
            requires: guards.to_vec(),
            status: Status::Pending,
            error: None,
            attempts: 0,
            retry_at_ms: None,
        });
    } else {
        let mut prior = Vec::new();
        for step in &plan.steps {
            let start = tasks.len();
            let mut dependencies = guards.to_vec();
            if step.run == "on-success" {
                dependencies.extend_from_slice(&prior);
            }
            flatten(&step.action, &dependencies, tasks);
            prior.extend(start..tasks.len());
        }
    }
}
impl Engine {
    /// Validate stopped workflow history with the boot decoder, before recovery.
    pub fn inspect_settled(directory: &Path) -> Result<()> {
        Self::inspect_with(directory, |_| ())
    }
    pub fn inspect_with<T>(directory: &Path, inspect: impl FnOnce(&Self) -> T) -> Result<T> {
        let engine = Self::read_locked(directory, false, true)?;
        if engine.ledger.runs.iter().any(|run| {
            matches!(run.status, Status::Pending | Status::Running)
                || run.error.as_deref() == Some("interrupted_effect")
                || run.tasks.iter().any(|t| {
                    t.status == Status::Running || t.error.as_deref() == Some("interrupted_effect")
                })
        }) {
            return Err(error("workflow_unsettled", "unsettled effect"));
        }
        Ok(inspect(&engine))
    }
    fn read_locked(directory: &Path, create: bool, refuse_pending: bool) -> Result<Self> {
        let directory = std::path::absolute(directory)
            .map_err(|_| error("workflow_storage", "invalid directory"))?;
        physical(&directory)?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if create {
            io(builder.create(&directory))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if io(fs::metadata(&directory))?.mode() & 0o077 != 0 {
                return Err(error(
                    "workflow_storage",
                    "ledger directory must be private",
                ));
            }
        }
        for name in ["owner.lock", "ledger.json", "ledger.next"] {
            private_file(&directory.join(name))?;
        }
        let lease = io(private_options()
            .create(create)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("owner.lock")))?;
        lease
            .try_lock()
            .map_err(|_| error("workflow_busy", "another workflow owner holds the ledger"))?;
        if refuse_pending && private_file(&directory.join("ledger.next"))? {
            return Err(error("workflow_storage", "pending publication"));
        }
        let path = directory.join("ledger.json");
        let ledger = if private_file(&path)? {
            if io(fs::metadata(&path))?.len() > MAX_BYTES {
                return Err(error("workflow_limit", "ledger too large"));
            }
            let l: Ledger = serde_json::from_slice(&io(fs::read(&path))?)
                .map_err(|_| error("workflow_storage", "invalid ledger"))?;
            if !matches!(l.version, 1..=4) || l.runs.len() > LIMIT {
                return Err(error("workflow_storage", "invalid ledger version or count"));
            }
            l
        } else {
            Ledger {
                retired: Default::default(),
                commitments: Default::default(),
                version: 1,
                runs: Vec::new(),
                cancelled_families: Vec::new(),
                disabled_families: Vec::new(),
                last_run: None,
            }
        };
        validate(&ledger)?;
        Ok(Self {
            path,
            _lease: lease,
            saved_bytes: admitted_bytes(&ledger, &[])?,
            ledger,
            poisoned: false,
        })
    }
    pub fn open(directory: &Path) -> Result<Self> {
        let admit = |engine: &Self| {
            if engine.ledger.version >= 4 {
                return Err(error("workflow_storage", "linked owner admission required"));
            }
            Ok(())
        };
        if directory.join("ledger.json").exists() {
            Self::open_existing_checked(directory, admit)
        } else {
            Self::open_checked(directory, admit)
        }
    }
    /// Admit linked owner state before persisting interrupted-effect recovery.
    pub fn open_checked(directory: &Path, admit: impl FnOnce(&Self) -> Result<()>) -> Result<Self> {
        Self::recover_after_admission(Self::read_locked(directory, true, false)?, admit)
    }
    /// Require the existing workflow lease and ledger before linked admission.
    pub fn open_existing_checked(
        directory: &Path,
        admit: impl FnOnce(&Self) -> Result<()>,
    ) -> Result<Self> {
        let engine = Self::read_locked(directory, false, false)?;
        if !private_file(&engine.path)? {
            return Err(error("workflow_storage", "missing linked ledger"));
        }
        Self::recover_after_admission(engine, admit)
    }
    fn recover_after_admission(
        mut engine: Self,
        admit: impl FnOnce(&Self) -> Result<()>,
    ) -> Result<Self> {
        admit(&engine)?;
        let mut changed = false;
        for run in &mut engine.ledger.runs {
            if run.tasks.iter().any(|t| t.status == Status::Running) {
                run.status = Status::Failed;
                run.error = Some("interrupted_effect".into());
                for task in &mut run.tasks {
                    if task.status == Status::Running {
                        task.status = Status::Failed;
                        task.error = Some("interrupted_effect".into());
                    }
                }
                changed = true;
            }
        }
        if changed {
            for index in 0..engine.ledger.runs.len() {
                engine.apply_failure_policy(index);
            }
            engine.save()?;
        }
        Ok(engine)
    }
    fn save(&mut self) -> Result<()> {
        if self.poisoned {
            return Err(error(
                "workflow_storage",
                "reopen after failed ledger write",
            ));
        }
        let result = (|| {
            let bytes = serde_json::to_vec(&self.ledger)
                .map_err(|_| error("workflow_storage", "ledger encoding"))?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(error("workflow_limit", "ledger too large"));
            }
            self.saved_bytes = bytes.len() as u64;
            let tmp = self.path.with_extension("next");
            if private_file(&tmp)? {
                io(fs::remove_file(&tmp))?;
            }
            private_file(&self.path)?;
            let mut f = io(private_options().create_new(true).write(true).open(&tmp))?;
            io(f.write_all(&bytes))?;
            io(f.sync_all())?;
            drop(f);
            io(fs::rename(&tmp, &self.path))?;
            #[cfg(unix)]
            io(File::open(self.path.parent().unwrap()).and_then(|f| f.sync_all()))?;
            Ok(())
        })();
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }
    pub fn runs(&self) -> &[Run] {
        &self.ledger.runs
    }
    /// Idempotency keys bind the entire request; a changed request is rejected.
    pub fn submit(
        &mut self,
        key: &str,
        service: &Value,
        action_id: &str,
        parameters: &Value,
        due_at_ms: u64,
        schedule: Schedule,
    ) -> Result<String> {
        self.submit_internal(
            key, service, action_id, parameters, due_at_ms, schedule, None, None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn submit_with_policy(
        &mut self,
        key: &str,
        service: &Value,
        action_id: &str,
        parameters: &Value,
        due_at_ms: u64,
        schedule: Schedule,
        policy: Policy,
    ) -> Result<String> {
        self.submit_internal(
            key,
            service,
            action_id,
            parameters,
            due_at_ms,
            schedule,
            Some(policy),
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn submit_internal(
        &mut self,
        key: &str,
        service: &Value,
        action_id: &str,
        parameters: &Value,
        due_at_ms: u64,
        schedule: Schedule,
        policy: Option<Policy>,
        cooperative: Option<Binding>,
    ) -> Result<String> {
        if self.poisoned {
            return Err(error(
                "workflow_storage",
                "reopen after failed ledger write",
            ));
        }
        if key.is_empty() || key.len() > 256 || key.starts_with("schedule:") {
            return Err(error("invalid_workflow", "invalid idempotency key"));
        }
        if serde_json::to_vec(service).map_or(true, |b| b.len() > 262144) {
            return Err(error("workflow_limit", "service record too large"));
        }
        schedule.validate_due(due_at_ms)?;
        let fingerprint = if let Some(b) = &cooperative {
            serde_json::to_string(&(
                "cooperative-v3",
                b,
                service,
                action_id,
                parameters,
                due_at_ms,
                &schedule,
                policy,
            ))
            .unwrap()
        } else if let Some(policy) = policy {
            serde_json::to_string(&(service, action_id, parameters, due_at_ms, &schedule, policy))
                .unwrap()
        } else {
            serde_json::to_string(&(service, action_id, parameters, due_at_ms, &schedule)).unwrap()
        };
        if let Some(run) = self.ledger.runs.iter().find(|r| r.key == key) {
            return if run.fingerprint == fingerprint && run.cooperative == cooperative {
                Ok(run.id.clone())
            } else {
                Err(error(
                    "idempotency_conflict",
                    "key already binds another request",
                ))
            };
        }
        text(&service["manifest"], "id")?;
        let plan = cooperative::bound_plan(service, action_id, parameters, cooperative.as_ref())?;
        if self.ledger.runs.len() >= LIMIT {
            return Err(error("workflow_limit", "ledger capacity reached"));
        }
        let mut tasks = Vec::new();
        flatten(&plan, &[], &mut tasks);
        let id = self.ledger.next_id(0)?;
        self.ledger.runs.push(Run {
            id: id.clone(),
            key: key.into(),
            service: service.clone(),
            action_id: action_id.into(),
            parameters: parameters.clone(),
            due_at_ms,
            schedule,
            policy,
            status: Status::Pending,
            tasks,
            error: None,
            schedule_error: None,
            origin: id.clone(),
            cooperative,
            fingerprint,
        });
        if admitted_bytes(&self.ledger, &[])? > MAX_BYTES {
            self.ledger.runs.pop();
            return Err(error("workflow_limit", "ledger byte capacity reached"));
        }
        if self.ledger.runs.last().unwrap().cooperative.is_some() {
            self.ledger.version = 4;
        } else if policy.is_some() {
            self.ledger.version = self.ledger.version.max(2);
        }
        self.save()?;
        Ok(id)
    }
    /// Cancel the occurrence and all queued occurrences of its schedule family.
    pub fn cancel(&mut self, id: &str) -> Result<()> {
        let origin = self
            .ledger
            .runs
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(|| error("unknown_run", "run not found"))?
            .origin
            .clone();
        if !self.ledger.cancelled_families.contains(&origin) {
            self.ledger.cancelled_families.push(origin.clone());
        }
        for run in &mut self.ledger.runs {
            if run.origin == origin && matches!(run.status, Status::Pending | Status::Running) {
                if run.cooperative.is_some() {
                    for t in &mut run.tasks {
                        if t.status == Status::Pending {
                            t.status = Status::Cancelled;
                            t.retry_at_ms = None;
                        }
                    }
                    if run.tasks.iter().any(|t| t.status == Status::Running) {
                        continue;
                    }
                }
                run.status = Status::Cancelled;
            }
        }
        self.save()
    }
    /// At most one native effect per call. Call repeatedly under the gateway's
    /// scheduler; cancellation and policy changes can intervene between effects.
    pub fn tick(
        &mut self,
        now_ms: u64,
        executor: &mut impl ActionExecutor,
    ) -> Result<Option<String>> {
        if self.poisoned {
            return Err(error(
                "workflow_storage",
                "reopen after failed ledger write",
            ));
        }
        self.schedule_next(now_ms)?;
        self.skip_overlapping(now_ms)?;
        let ready = |r: &Run| {
            r.cooperative.is_none()
                && r.due_at_ms <= now_ms
                && matches!(r.status, Status::Pending | Status::Running)
                && r.tasks
                    .iter()
                    .find(|t| t.status == Status::Pending)
                    .is_some_and(|t| {
                        t.retry_at_ms.is_none_or(|due| due <= now_ms)
                            && t.requires.iter().all(|i| {
                                !matches!(r.tasks[*i].status, Status::Pending | Status::Running)
                            })
                    })
        };
        let legacy = self
            .ledger
            .runs
            .iter()
            .position(|r| r.policy.is_none() && ready(r));
        let last = self
            .ledger
            .last_run
            .as_ref()
            .and_then(|id| self.ledger.runs.iter().position(|r| &r.id == id));
        let selected = legacy.or_else(|| {
            (0..self.ledger.runs.len())
                .map(|offset| (last.map_or(0, |i| i + 1) + offset) % self.ledger.runs.len())
                .find(|i| ready(&self.ledger.runs[*i]))
        });
        let Some(index) = selected else {
            return Ok(None);
        };
        let run = &self.ledger.runs[index];
        // Authorize the entire expanded action tree before the first effect and
        // again each tick. Workflow-container permissions are never omitted.
        let plan =
            cooperative::bound_plan(&run.service, &run.action_id, &run.parameters, run.binding())?;
        fn authorize(p: &PlannedAction, s: &Value, e: &mut impl ActionExecutor) -> Result<()> {
            e.authorize(s, &p.action_id, &p.parameters)?;
            for step in &p.steps {
                authorize(&step.action, s, e)?;
            }
            Ok(())
        }
        if let Err(e) = authorize(&plan, &run.service, executor) {
            self.ledger.runs[index].status = Status::Failed;
            self.ledger.runs[index].error = Some(bounded_code(&e.code));
            self.apply_failure_policy(index);
            self.save()?;
            return Ok(Some(self.ledger.runs[index].id.clone()));
        }
        let run = &mut self.ledger.runs[index];
        for t in 0..run.tasks.len() {
            if run.tasks[t].status == Status::Pending
                && run.tasks[t]
                    .requires
                    .iter()
                    .any(|i| matches!(run.tasks[*i].status, Status::Failed | Status::Skipped))
            {
                run.tasks[t].status = Status::Skipped;
            }
        }
        let next = run.tasks.iter().position(|t| {
            t.status == Status::Pending
                && t.retry_at_ms.is_none_or(|due| due <= now_ms)
                && t.requires
                    .iter()
                    .all(|i| run.tasks[*i].status == Status::Succeeded)
        });
        if let Some(task) = next {
            run.status = Status::Running;
            run.tasks[task].status = Status::Running;
            run.tasks[task].attempts = run.tasks[task]
                .attempts
                .checked_add(1)
                .ok_or_else(|| error("workflow_storage", "attempt counter exhausted"))?;
            run.tasks[task].retry_at_ms = None;
            self.save()?; // durable claim MUST precede effect
            self.poisoned = true; // an unwinding executor requires reopen/reconciliation
            let run = &self.ledger.runs[index];
            let result = executor.execute(
                &run.service,
                &run.tasks[task].action_id,
                &run.tasks[task].parameters,
            );
            let retry = result.as_ref().err().is_some_and(|e| {
                run.policy
                    .is_some_and(|p| p.failure_policy == FailurePolicy::Retry)
                    && run.tasks[task].attempts < 3
                    && run.service["manifest"]["actions"][&run.tasks[task].action_id]["retrySafe"]
                        == true
                    && executor.retry_safe_failure(
                        &run.service,
                        &run.tasks[task].action_id,
                        &run.tasks[task].parameters,
                        e,
                    )
            });
            self.poisoned = false;
            let task = &mut self.ledger.runs[index].tasks[task];
            match result {
                Ok(()) => {
                    task.status = Status::Succeeded;
                    task.error = None;
                }
                Err(e) => {
                    task.status = Status::Failed;
                    task.error = Some(bounded_code(&e.code));
                    if retry && let Some(due) = now_ms.checked_add(60_000) {
                        task.status = Status::Pending;
                        task.retry_at_ms = Some(due);
                    }
                }
            }
        }
        let run = &mut self.ledger.runs[index];
        if !run.tasks.iter().any(|t| t.status == Status::Pending) {
            run.status = if run.tasks.iter().any(|t| t.status == Status::Failed) {
                Status::Failed
            } else {
                Status::Succeeded
            };
        }
        self.apply_failure_policy(index);
        let id = self.ledger.runs[index].id.clone();
        self.ledger.last_run = Some(id.clone());
        self.save()?;
        self.schedule_next(now_ms)?;
        Ok(Some(id))
    }
    fn apply_failure_policy(&mut self, index: usize) {
        let run = &self.ledger.runs[index];
        if run.status != Status::Failed
            || !run
                .policy
                .is_some_and(|p| p.failure_policy == FailurePolicy::DisableSchedule)
        {
            return;
        }
        let origin = run.origin.clone();
        if !self.ledger.disabled_families.contains(&origin) {
            self.ledger.disabled_families.push(origin.clone());
        }
        self.ledger.runs[index].schedule_error = Some("schedule_disabled".into());
        for (other, run) in self.ledger.runs.iter_mut().enumerate() {
            if other != index
                && run.origin == origin
                && matches!(run.status, Status::Pending | Status::Running)
            {
                run.status = Status::Skipped;
                run.error = Some("schedule_disabled".into());
                for task in &mut run.tasks {
                    if task.status == Status::Pending {
                        task.status = Status::Skipped;
                    }
                }
            }
        }
    }
    fn skip_overlapping(&mut self, now_ms: u64) -> Result<()> {
        let mut changed = false;
        for index in 0..self.ledger.runs.len() {
            let run = &self.ledger.runs[index];
            if run.status != Status::Pending
                || run.due_at_ms > now_ms
                || !run
                    .policy
                    .is_some_and(|p| p.concurrency_policy == ConcurrencyPolicy::SkipIfRunning)
            {
                continue;
            }
            if self.ledger.runs.iter().any(|other| {
                other.status == Status::Running
                    && other.service["manifest"]["id"] == run.service["manifest"]["id"]
                    && other.action_id == run.action_id
            }) {
                let run = &mut self.ledger.runs[index];
                run.status = Status::Skipped;
                run.error = Some("action_already_running".into());
                for task in &mut run.tasks {
                    task.status = Status::Skipped;
                }
                changed = true;
            }
        }
        if changed {
            self.save()?;
        }
        Ok(())
    }
    fn schedule_next(&mut self, now_ms: u64) -> Result<()> {
        self.retire_occurrences(false, |_, _, _, _| {
            Err(error("workflow_storage", "owner required"))
        })?;
        // Only a family frontier can generate a new occurrence. Preserve
        // old ledgers' repair path for a missing successor before retirement.
        let mut latest = std::collections::BTreeMap::new();
        if self.ledger.version >= 3 {
            for row in &self.ledger.runs {
                latest.insert(&row.origin, &row.id);
            }
        }
        let mut next = Vec::new();
        let mut blocked = Vec::new();
        for (index, run) in self.ledger.runs.iter().enumerate() {
            if latest.get(&run.origin).is_some_and(|id| **id != run.id) {
                continue;
            }
            if self.ledger.cancelled_families.contains(&run.origin)
                || self.ledger.disabled_families.contains(&run.origin)
            {
                continue;
            }
            if run.cooperative.is_some() && run.error.as_deref() == Some("interrupted_effect") {
                continue;
            }
            if (run.cooperative.is_none() && run.policy.is_some() && run.due_at_ms <= now_ms)
                || matches!(
                    run.status,
                    Status::Succeeded | Status::Failed | Status::Skipped
                )
            {
                let due = match run.schedule.next_after(run.due_at_ms) {
                    Ok(Some(due)) => due,
                    Ok(None) => continue,
                    Err(e) => {
                        blocked.push((
                            index,
                            if e.code == "schedule_overflow" {
                                "schedule_overflow"
                            } else {
                                "schedule_exhausted"
                            },
                        ));
                        continue;
                    }
                };
                let key = format!("schedule:{}:{}", run.origin, due);
                if !self.ledger.runs.iter().any(|r| r.key == key) {
                    if self.ledger.runs.len() + next.len() >= LIMIT {
                        blocked.push((index, "schedule_capacity"));
                        continue;
                    }
                    let mut scheduled = run.clone();
                    scheduled.id = self.ledger.next_id(next.len())?;
                    scheduled.key = key;
                    scheduled.due_at_ms = due;
                    scheduled.status = Status::Pending;
                    scheduled.error = None;
                    scheduled.schedule_error = None;
                    for task in &mut scheduled.tasks {
                        task.status = Status::Pending;
                        task.error = None;
                        task.attempts = 0;
                        task.retry_at_ms = None;
                    }
                    next.push(scheduled);
                    if admitted_bytes(&self.ledger, &next)? > MAX_BYTES {
                        next.pop();
                        blocked.push((index, "schedule_byte_capacity"));
                    }
                }
            }
        }
        let mut changed = !next.is_empty();
        for (index, code) in blocked {
            if self.ledger.runs[index].schedule_error.as_deref() != Some(code) {
                self.ledger.runs[index].schedule_error = Some(code.into());
                changed = true;
            }
        }
        if changed {
            self.ledger.runs.extend(next);
            self.save()?;
        }
        Ok(())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Explicit unlock also releases a transient fork-inherited copy before
        // another thread's child has reached exec/closed its inherited handles.
        let _ = self._lease.unlock();
    }
}
