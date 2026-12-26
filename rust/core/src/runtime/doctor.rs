//! Manifest-owned native doctor inputs. Commands and output never serialize.
use super::*;
use lasso_process::task::{Completion, OwnedTask, TaskState};
use sha2::{Digest, Sha256};
use std::io::Read;
const KEY: &str = "doctor-runs-v1";
const MAX_DIGEST_BYTES: u64 = 32 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DoctorResult {
    pub service_id: String,
    pub scope: String,
    pub binding: String,
    pub status: String,
    pub at: String,
    pub finished_at: String,
    pub step_count: u64,
    pub completed_steps: u64,
    pub failed_steps: u64,
    pub timed_out_steps: u64,
    pub blocked: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    capacity: String,
}
type Ledger = BTreeMap<String, DoctorResult>;
pub struct DoctorRun {
    key: String,
    prepared: Prepared,
    next: usize,
    task: Option<OwnedTask>,
    cancel: bool,
}
impl DoctorRun {
    pub fn request_cancel(&mut self) {
        self.cancel = true;
        if let Some(task) = &self.task {
            task.request_cancel();
        }
    }
}
fn stamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn unfinished(status: &str) -> bool {
    matches!(status, "prepared" | "running" | "unknown_after_crash")
}
fn reserved(ledger: &Ledger) -> Ledger {
    let mut result = ledger.clone();
    for record in result.values_mut() {
        record.capacity = if matches!(record.status.as_str(), "prepared" | "running") {
            let used = record.status.len()
                + record.completed_steps.to_string().len()
                + record.failed_steps.to_string().len()
                + record.timed_out_steps.to_string().len()
                + record.blocked.to_string().len();
            "r".repeat(128 - used)
        } else {
            String::new()
        };
    }
    result
}

impl Runtime {
    fn doctor_ledger(&self) -> Result<Ledger> {
        let ledger: Ledger =
            serde_json::from_value(self.workspace.read(KEY)?.unwrap_or(json!({})))?;
        ensure!(ledger.len() <= 128, "doctor ledger limit");
        ensure!(
            serde_json::to_vec(&ledger)?.len() <= 65_536,
            "doctor ledger bytes limit"
        );
        for (key, r) in &ledger {
            part(&r.service_id)?;
            ensure!(
                hex(key)
                    && hex(&r.scope)
                    && r.binding.starts_with("doctor-")
                    && r.binding.len() == 71
                    && hex(&r.binding[7..]),
                "invalid doctor binding"
            );
            ensure!(
                matches!(
                    r.status.as_str(),
                    "prepared"
                        | "running"
                        | "succeeded"
                        | "failed"
                        | "cancelled"
                        | "unknown_after_crash"
                ),
                "invalid doctor phase"
            );
            ensure!(
                r.step_count <= 32
                    && r.completed_steps <= r.step_count
                    && r.failed_steps <= r.completed_steps
                    && r.timed_out_steps <= r.failed_steps,
                "invalid doctor counts"
            );
            ensure!(
                r.capacity.len() <= 128 && r.capacity.bytes().all(|b| b == b'r'),
                "invalid doctor capacity"
            );
            ensure!(
                matches!(r.status.as_str(), "prepared" | "running") || r.capacity.is_empty(),
                "invalid terminal doctor capacity"
            );
            match r.status.as_str() {
                "prepared" => ensure!(
                    r.completed_steps == 0 && !r.blocked,
                    "invalid prepared doctor counts"
                ),
                "running" => ensure!(
                    r.completed_steps < r.step_count && !r.blocked,
                    "invalid running doctor counts"
                ),
                "succeeded" => ensure!(
                    r.completed_steps == r.step_count && !r.blocked,
                    "invalid succeeded doctor counts"
                ),
                "failed" => ensure!(r.blocked, "invalid failed doctor counts"),
                "cancelled" => ensure!(!r.blocked, "invalid cancelled doctor counts"),
                _ => (),
            }
            for at in [&r.at, &r.finished_at] {
                ensure!(
                    at.len() == 24 && chrono::DateTime::parse_from_rfc3339(at).is_ok(),
                    "invalid doctor time"
                );
            }
        }
        Ok(ledger)
    }
    fn commit_doctor(&mut self, ledger: &Ledger, phase: &str) -> Result<()> {
        ensure!(!self.blocked, "workspace recovery required");
        let value = serde_json::to_value(reserved(ledger))?;
        ensure!(
            serde_json::to_vec(&value)?.len() <= 65_536,
            "doctor ledger bytes limit"
        );
        let observe = self.observer;
        match self.workspace.commit_observed(
            self.revision,
            vec![Change::put(KEY, value)],
            |phase| {
                let name = match phase {
                    lasso_state::CommitPhase::CandidateSynced => {
                        "doctor_persistence:CandidateSynced"
                    }
                    lasso_state::CommitPhase::JournalSynced => "doctor_persistence:JournalSynced",
                    lasso_state::CommitPhase::Published => "doctor_persistence:Published",
                    lasso_state::CommitPhase::Accepted => "doctor_persistence:Accepted",
                    lasso_state::CommitPhase::Cleaned => "doctor_persistence:Cleaned",
                };
                observe(name);
            },
        ) {
            Ok(revision) => self.revision = revision,
            Err(error) => {
                self.blocked = true;
                return Err(error.into());
            }
        }
        (self.observer)(phase);
        Ok(())
    }
    pub(super) fn recover_doctors(&mut self) -> Result<bool> {
        let mut ledger = self.doctor_ledger()?;
        let unresolved = ledger.values().any(|r| unfinished(&r.status));
        let mut changed = false;
        for record in ledger
            .values_mut()
            .filter(|r| matches!(r.status.as_str(), "prepared" | "running"))
        {
            record.status = "unknown_after_crash".into();
            changed = true;
        }
        if changed {
            self.commit_doctor(&ledger, "doctor_recovered_uncertain")?;
        }
        if unresolved {
            self.fresh_startup = false;
        }
        Ok(unresolved)
    }
    pub fn doctor_result(&self, key: &str, scope: &str) -> Result<Option<DoctorResult>> {
        ensure!(hex(key) && hex(scope), "invalid doctor result scope");
        Ok(self
            .doctor_ledger()?
            .remove(key)
            .filter(|r| r.scope == scope))
    }
    pub fn begin_doctor(
        &mut self,
        revision: u64,
        id: &str,
        binding: &str,
        key: &str,
        scope: &str,
    ) -> Result<DoctorRun> {
        ensure!(
            !self.blocked && revision == self.revision && hex(key) && hex(scope),
            "stale doctor request"
        );
        let mut ledger = self.doctor_ledger()?;
        ensure!(
            !ledger.contains_key(key)
                && ledger.len() < 128
                && !ledger.values().any(|r| unfinished(&r.status)),
            "doctor work already admitted"
        );
        let prepared = self.prepare_doctor(id)?;
        ensure!(binding == prepared.binding, "doctor inputs changed");
        let at = stamp();
        ledger.insert(
            key.into(),
            DoctorResult {
                service_id: id.into(),
                scope: scope.into(),
                binding: binding.into(),
                status: "prepared".into(),
                at: at.clone(),
                finished_at: at,
                step_count: prepared.steps.len() as u64,
                completed_steps: 0,
                failed_steps: 0,
                timed_out_steps: 0,
                blocked: false,
                capacity: String::new(),
            },
        );
        let mut projected = self.workspace.snapshot()?;
        projected.generation = u64::MAX;
        projected
            .documents
            .insert(KEY.into(), serde_json::to_value(reserved(&ledger))?);
        ensure!(
            serde_json::to_vec(&projected)?.len() <= lasso_state::MAX_NATIVE_BYTES,
            "doctor terminal capacity unavailable"
        );
        // Pending records occupy their future terminal/unknown bytes now. The
        // fixed-size padding shrinks as counters grow and disappears at terminal.
        self.commit_doctor(&ledger, "doctor_prepared")?;
        Ok(DoctorRun {
            key: key.into(),
            prepared,
            next: 0,
            task: None,
            cancel: false,
        })
    }
    /// Polling never returns completion before its public counts are committed.
    pub fn poll_doctor(&mut self, run: &mut DoctorRun) -> Result<Option<DoctorResult>> {
        ensure!(!self.blocked, "workspace recovery required");
        let mut ledger = self.doctor_ledger()?;
        let record = ledger.get_mut(&run.key).context("doctor intent missing")?;
        ensure!(
            matches!(record.status.as_str(), "prepared" | "running"),
            "doctor owner no longer admitted"
        );
        if let Some(task) = run.task.as_mut() {
            match task.poll() {
                Ok(TaskState::Running) => return Ok(None),
                Err(_) => {
                    record.status = "unknown_after_crash".into();
                    record.finished_at = stamp();
                    self.commit_doctor(&ledger, "doctor_uncertain")?;
                    run.task = None;
                    self.blocked = true;
                    return Ok(self.doctor_ledger()?.remove(&run.key));
                }
                Ok(TaskState::Terminal(outcome)) => {
                    record.completed_steps += 1;
                    let ok = outcome.completion() == Completion::Exited
                        && outcome.exit_code() == Some(0);
                    if !ok {
                        record.failed_steps += 1;
                    }
                    if outcome.completion() == Completion::TimedOut {
                        record.timed_out_steps += 1;
                    }
                    if outcome.completion() == Completion::Cancelled || run.cancel {
                        record.status = "cancelled".into();
                    } else if !ok
                        && run.prepared.steps[run.next].policy == DoctorFailurePolicy::Block
                    {
                        record.status = "failed".into();
                        record.blocked = true;
                    }
                    run.next += 1;
                    run.task = None;
                }
            }
        }
        if run.cancel && record.status != "failed" {
            record.status = "cancelled".into();
        }
        if run.next == run.prepared.steps.len() && record.status == "running" {
            record.status = "succeeded".into();
        }
        if !matches!(record.status.as_str(), "prepared" | "running") {
            record.finished_at = stamp();
            (self.observer)("doctor_finalizing");
            self.commit_doctor(&ledger, "doctor_completed")?;
            return Ok(self.doctor_ledger()?.remove(&run.key));
        }
        let current = self.prepare_doctor(&record.service_id);
        if !current.as_ref().is_ok_and(|p| p.binding == record.binding) {
            record.status = "failed".into();
            record.blocked = true;
            record.finished_at = stamp();
            self.commit_doctor(&ledger, "doctor_drift_refused")?;
            return Ok(self.doctor_ledger()?.remove(&run.key));
        }
        let mut current = current?;
        let step = current.steps.remove(run.next);
        let run_root = directory(&self.base, "run")?;
        directory(&run_root, &record.service_id)?;
        record.status = "running".into();
        self.commit_doctor(&ledger, "doctor_launch_intent")?;
        match OwnedTask::start(&self.custodian, step.spec, step.timeout) {
            Ok(task) => {
                run.task = Some(task);
                (self.observer)("doctor_task_admitted");
            }
            Err(_) => {
                let record = ledger.get_mut(&run.key).unwrap();
                record.status = "unknown_after_crash".into();
                record.finished_at = stamp();
                self.commit_doctor(&ledger, "doctor_launch_uncertain")?;
                self.blocked = true;
                return Ok(self.doctor_ledger()?.remove(&run.key));
            }
        }
        Ok(None)
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DoctorFailurePolicy {
    Block,
    Warn,
    Ignore,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Declaration {
    enabled: Option<bool>,
    timeout_seconds: Option<u64>,
    failure_policy: Option<DoctorFailurePolicy>,
    #[serde(default)]
    steps: Vec<Step>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Step {
    name: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    cwd: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    timeout_seconds: Option<u64>,
    failure_policy: Option<DoctorFailurePolicy>,
}
pub(super) struct PreparedStep {
    pub spec: LaunchSpec,
    pub timeout: Duration,
    pub policy: DoctorFailurePolicy,
}
pub(super) struct Prepared {
    pub binding: String,
    pub steps: Vec<PreparedStep>,
}

fn declared_cwd(root: &Path, raw: Option<&str>) -> Result<PathBuf> {
    let mut path = root.to_owned();
    if let Some(raw) = raw {
        let raw = raw.strip_prefix("./").unwrap_or(raw);
        ensure!(raw.len() <= 1024 && !raw.is_empty(), "invalid doctor cwd");
        if raw != "." {
            for piece in raw.split('/') {
                part(piece)?;
                path.push(piece);
                plain(&path, true)?;
            }
        }
    }
    plain(&path, true)?;
    Ok(path)
}

impl Runtime {
    pub fn doctor_binding(&self, id: &str) -> Result<String> {
        Ok(self.prepare_doctor(id)?.binding)
    }

    pub(super) fn prepare_doctor(&self, id: &str) -> Result<Prepared> {
        part(id)?;
        ensure!(!self.blocked, "workspace recovery required");
        self.validate_current()?;
        let manifest = self.inventory.services.get(id).context("unknown service")?;
        let raw = manifest.get("doctor").context("doctor not configured")?;
        ensure!(
            serde_json::to_vec(raw)?.len() <= 65_536,
            "doctor declaration limit"
        );
        let doctor: Declaration = serde_json::from_value(raw.clone())?;
        ensure!(
            doctor.enabled == Some(true) && !doctor.steps.is_empty(),
            "doctor not configured"
        );
        ensure!(doctor.steps.len() <= 32, "doctor step limit");
        let root = self.inventory.root.join(id);
        plain(&root, true)?;
        let mut total = 0u64;
        let mut steps = Vec::new();
        let mut digested = 0u64;
        let mut files = BTreeMap::<PathBuf, String>::new();
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(&(
            "native-doctor-v1",
            &self.workspace_root,
            &self.inventory.digest,
            id,
            raw,
        ))?);
        for step in doctor.steps {
            ensure!(
                !step.name.is_empty()
                    && step.name.len() <= 128
                    && !step.name.contains(['\0', '\n', '\r']),
                "invalid doctor step name"
            );
            let seconds = step
                .timeout_seconds
                .or(doctor.timeout_seconds)
                .unwrap_or(30);
            ensure!((1..=300).contains(&seconds), "invalid doctor timeout");
            total = total
                .checked_add(seconds)
                .context("doctor timeout overflow")?;
            ensure!(total <= 300, "doctor total timeout limit");
            let policy = step
                .failure_policy
                .or(doctor.failure_policy)
                .unwrap_or(DoctorFailurePolicy::Block);
            let program = PathBuf::from(&step.command);
            ensure!(program.is_absolute(), "explicit doctor program required");
            plain(&program, false)?;
            setup::native_program(&program)?;
            let executable = if let Some(digest) = files.get(&program) {
                digest.clone()
            } else {
                let file = fs::File::open(&program)?;
                let length = file.metadata()?.len();
                digested = digested
                    .checked_add(length)
                    .context("doctor digest overflow")?;
                ensure!(
                    length > 0 && digested <= MAX_DIGEST_BYTES,
                    "doctor aggregate digest limit"
                );
                let mut executable = Sha256::new();
                ensure!(
                    std::io::copy(&mut file.take(length + 1), &mut executable)? == length,
                    "doctor program changed"
                );
                let digest = format!("{:x}", executable.finalize());
                files.insert(program.clone(), digest.clone());
                digest
            };
            let cwd = declared_cwd(&root, step.cwd.as_deref())?;
            let config = Config::with_root(&json!({"id":id,"env":step.env}), Some(&root))?;
            let spec = LaunchSpec {
                program,
                args: config.args(&step.args)?,
                cwd,
                env: config.env,
                ports: vec![],
                health: None,
                log_capacity: 65_536,
                startup_timeout_ms: 5000,
                lease_path: Some(self.base.join("run").join(id).join("doctor-custody.lock")),
            };
            setup::literal_arguments(&spec)?;
            spec.validate()?;
            hash.update(serde_json::to_vec(&(executable, &spec, seconds, policy))?);
            steps.push(PreparedStep {
                spec,
                timeout: Duration::from_secs(seconds),
                policy,
            });
        }
        Ok(Prepared {
            binding: format!("doctor-{:x}", hash.finalize()),
            steps,
        })
    }
}
