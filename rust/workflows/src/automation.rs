//! Durable, cooperative managed execution. The caller supplies time and native policy.
use crate::{PlannedAction, Result, error, plan_action, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Schedule {
    Once,
    Interval {
        every_ms: u64,
    },
    /// Supported reference cron subset: `* * * * *` or `*/N * * * *`, UTC only.
    Cron {
        expression: String,
        timezone: String,
    },
}
impl Schedule {
    fn interval(&self) -> Result<Option<u64>> {
        match self {
            Self::Once => Ok(None),
            Self::Interval { every_ms } if *every_ms > 0 => Ok(Some(*every_ms)),
            Self::Cron {
                expression,
                timezone,
            } if timezone == "UTC" => {
                let parts: Vec<_> = expression.split_whitespace().collect();
                if parts.len() == 5 && parts[1..] == ["*", "*", "*", "*"] {
                    let n = if parts[0] == "*" {
                        Some(1)
                    } else {
                        parts[0]
                            .strip_prefix("*/")
                            .and_then(|s| s.parse::<u64>().ok())
                    };
                    if let Some(n) = n.filter(|n| *n > 0 && *n <= 60 && 60 % n == 0) {
                        return Ok(Some(n * 60_000));
                    }
                }
                Err(error(
                    "unsupported_schedule",
                    "supported UTC cron: * or */N minutes, N divides 60",
                ))
            }
            _ => Err(error(
                "unsupported_schedule",
                "invalid interval or unsupported timezone",
            )),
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
    pub status: Status,
    pub tasks: Vec<Task>,
    pub error: Option<String>,
    #[serde(default)]
    pub schedule_error: Option<String>,
    fingerprint: String,
    origin: String,
}
#[derive(Default, Serialize, Deserialize)]
struct Ledger {
    version: u32,
    runs: Vec<Run>,
    #[serde(default)]
    cancelled_families: Vec<String>,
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
    let mut ids = std::collections::HashSet::new();
    let mut keys = std::collections::HashSet::new();
    for run in &ledger.runs {
        if !ids.insert(&run.id) || !keys.insert(&run.key) || run.origin.is_empty() {
            return Err(error(
                "workflow_storage",
                "duplicate or invalid ledger identity",
            ));
        }
        run.schedule.interval()?;
        let plan = plan_action(&run.service, &run.action_id, &run.parameters)?;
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
}
fn flatten(plan: &PlannedAction, guards: &[usize], tasks: &mut Vec<Task>) {
    if plan.steps.is_empty() {
        tasks.push(Task {
            action_id: plan.action_id.clone(),
            parameters: plan.parameters.clone(),
            requires: guards.to_vec(),
            status: Status::Pending,
            error: None,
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
    pub fn open(directory: &Path) -> Result<Self> {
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
        io(builder.create(&directory))?;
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
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("owner.lock")))?;
        lease
            .try_lock()
            .map_err(|_| error("workflow_busy", "another workflow owner holds the ledger"))?;
        let path = directory.join("ledger.json");
        let ledger = if private_file(&path)? {
            if io(fs::metadata(&path))?.len() > MAX_BYTES {
                return Err(error("workflow_limit", "ledger too large"));
            }
            let l: Ledger = serde_json::from_slice(&io(fs::read(&path))?)
                .map_err(|_| error("workflow_storage", "invalid ledger"))?;
            if l.version != 1 || l.runs.len() > LIMIT {
                return Err(error("workflow_storage", "invalid ledger version or count"));
            }
            l
        } else {
            Ledger {
                version: 1,
                runs: Vec::new(),
                cancelled_families: Vec::new(),
            }
        };
        validate(&ledger)?;
        let mut engine = Self {
            path,
            _lease: lease,
            ledger,
            poisoned: false,
        };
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
        let interval = schedule.interval()?;
        if matches!(schedule, Schedule::Cron { .. }) && !due_at_ms.is_multiple_of(interval.unwrap())
        {
            return Err(error(
                "unsupported_schedule",
                "cron due time must align to UTC slot",
            ));
        }
        let fingerprint =
            serde_json::to_string(&(service, action_id, parameters, due_at_ms, &schedule)).unwrap();
        if let Some(run) = self.ledger.runs.iter().find(|r| r.key == key) {
            return if run.fingerprint == fingerprint {
                Ok(run.id.clone())
            } else {
                Err(error(
                    "idempotency_conflict",
                    "key already binds another request",
                ))
            };
        }
        text(&service["manifest"], "id")?;
        let plan = plan_action(service, action_id, parameters)?;
        if self.ledger.runs.len() >= LIMIT {
            return Err(error("workflow_limit", "ledger capacity reached"));
        }
        let mut tasks = Vec::new();
        flatten(&plan, &[], &mut tasks);
        let id = format!("run-{}", self.ledger.runs.len() + 1);
        self.ledger.runs.push(Run {
            id: id.clone(),
            key: key.into(),
            service: service.clone(),
            action_id: action_id.into(),
            parameters: parameters.clone(),
            due_at_ms,
            schedule,
            status: Status::Pending,
            tasks,
            error: None,
            schedule_error: None,
            origin: id.clone(),
            fingerprint,
        });
        if admitted_bytes(&self.ledger, &[])? > MAX_BYTES {
            self.ledger.runs.pop();
            return Err(error("workflow_limit", "ledger byte capacity reached"));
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
        self.schedule_next()?;
        let Some(index) = self.ledger.runs.iter().position(|r| {
            r.due_at_ms <= now_ms && matches!(r.status, Status::Pending | Status::Running)
        }) else {
            return Ok(None);
        };
        let run = &self.ledger.runs[index];
        // Authorize the entire expanded action tree before the first effect and
        // again each tick. Workflow-container permissions are never omitted.
        let plan = plan_action(&run.service, &run.action_id, &run.parameters)?;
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
                && t.requires
                    .iter()
                    .all(|i| run.tasks[*i].status == Status::Succeeded)
        });
        if let Some(task) = next {
            run.status = Status::Running;
            run.tasks[task].status = Status::Running;
            self.save()?; // durable claim MUST precede effect
            self.poisoned = true; // an unwinding executor requires reopen/reconciliation
            let run = &self.ledger.runs[index];
            let result = executor.execute(
                &run.service,
                &run.tasks[task].action_id,
                &run.tasks[task].parameters,
            );
            self.poisoned = false;
            let task = &mut self.ledger.runs[index].tasks[task];
            match result {
                Ok(()) => task.status = Status::Succeeded,
                Err(e) => {
                    task.status = Status::Failed;
                    task.error = Some(bounded_code(&e.code));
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
        self.save()?;
        let id = self.ledger.runs[index].id.clone();
        self.schedule_next()?;
        Ok(Some(id))
    }
    fn schedule_next(&mut self) -> Result<()> {
        let mut next = Vec::new();
        let mut blocked = Vec::new();
        for (index, run) in self.ledger.runs.iter().enumerate() {
            if self.ledger.cancelled_families.contains(&run.origin) {
                continue;
            }
            if matches!(run.status, Status::Succeeded | Status::Failed)
                && let Some(interval) = run.schedule.interval()?
            {
                let Some(due) = run.due_at_ms.checked_add(interval) else {
                    blocked.push((index, "schedule_overflow"));
                    continue;
                };
                let key = format!("schedule:{}:{}", run.origin, due);
                if !self.ledger.runs.iter().any(|r| r.key == key) {
                    if self.ledger.runs.len() + next.len() >= LIMIT {
                        blocked.push((index, "schedule_capacity"));
                        continue;
                    }
                    let mut scheduled = run.clone();
                    scheduled.id = format!("run-{}", self.ledger.runs.len() + next.len() + 1);
                    scheduled.key = key;
                    scheduled.due_at_ms = due;
                    scheduled.status = Status::Pending;
                    scheduled.error = None;
                    scheduled.schedule_error = None;
                    for task in &mut scheduled.tasks {
                        task.status = Status::Pending;
                        task.error = None;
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
