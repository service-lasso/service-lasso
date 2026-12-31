//! Manifest-owned native doctor inputs. Commands and output never serialize.
use super::*;
use lasso_process::task::{Completion, OwnedTask, TaskState};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek};
pub(super) const KEY: &str = "doctor-runs-v1";
const MAX_DIGEST_BYTES: u64 = 32 * 1024 * 1024;
fn native_header(file: &mut fs::File) -> Result<()> {
    let mut header = [0u8; 4096];
    let n = file.read(&mut header)?;
    file.rewind()?;
    let valid = if cfg!(target_os = "linux") {
        n >= 64
            && &header[..4] == b"\x7fELF"
            && header[5] == 1
            && matches!(
                (
                    std::env::consts::ARCH,
                    u16::from_le_bytes([header[18], header[19]])
                ),
                ("x86_64", 62) | ("aarch64", 183) | ("x86", 3)
            )
    } else if cfg!(windows) && n >= 64 && &header[..2] == b"MZ" {
        let offset = u32::from_le_bytes(header[60..64].try_into()?) as usize;
        offset.checked_add(6).is_some_and(|end| end <= n)
            && &header[offset..offset + 4] == b"PE\0\0"
            && matches!(
                (
                    std::env::consts::ARCH,
                    u16::from_le_bytes([header[offset + 4], header[offset + 5]])
                ),
                ("x86_64", 0x8664) | ("aarch64", 0xaa64) | ("x86", 0x14c)
            )
    } else if cfg!(target_os = "macos") {
        n >= 32
            && header[..4] == [0xcf, 0xfa, 0xed, 0xfe]
            && matches!(
                (
                    std::env::consts::ARCH,
                    u32::from_le_bytes(header[4..8].try_into()?)
                ),
                ("x86_64", 0x01000007) | ("aarch64", 0x0100000c)
            )
    } else {
        false
    };
    ensure!(
        valid,
        "unsupported doctor executable format or architecture"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            file.metadata()?.permissions().mode() & 0o111 != 0,
            "doctor program is not executable"
        );
    }
    Ok(())
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DoctorClaim {
    pub request: String,
    pub plan_id: String,
    pub operation_id: String,
    pub correlation_id: String,
    pub definition_revision: String,
    pub generation: u64,
    pub epoch: u64,
    pub expires_at: String,
}
impl DoctorClaim {
    fn valid(&self) -> bool {
        let prefixed = |value: &str, prefix: &str| {
            value
                .strip_prefix(prefix)
                .is_some_and(|tail| tail.len() == 32 && tail.bytes().all(|b| b.is_ascii_hexdigit()))
        };
        hex(&self.request)
            && prefixed(&self.plan_id, "doctor-plan-")
            && prefixed(&self.operation_id, "doctor-operation-")
            && self.correlation_id.len() == 32
            && self.correlation_id.bytes().all(|b| b.is_ascii_hexdigit())
            && hex(&self.definition_revision)
            && self.epoch > 0
            && self.generation > 0
            && self.expires_at.len() == 24
            && chrono::DateTime::parse_from_rfc3339(&self.expires_at).is_ok()
    }
}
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<DoctorClaim>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    capacity: String,
}
pub(super) type Ledger = BTreeMap<String, DoctorResult>;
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
pub(super) fn unfinished(status: &str) -> bool {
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
        Self::decode_doctors(self.workspace.read(KEY)?, self.revision)
    }
    pub(super) fn decode_doctors(value: Option<V>, revision: u64) -> Result<Ledger> {
        let ledger: Ledger = serde_json::from_value(value.unwrap_or(json!({})))?;
        ensure!(ledger.len() <= 128, "doctor ledger limit");
        let mut operations = BTreeSet::new();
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
            if let Some(claim) = &r.claim {
                ensure!(
                    claim.valid()
                        && claim.generation < revision
                        && claim.expires_at >= r.at
                        && operations.insert(&claim.operation_id),
                    "invalid doctor operation claim"
                );
            }
        }
        Ok(ledger)
    }
    pub(super) fn doctor_custody_occupied(&self) -> Result<bool> {
        Ok(self
            .doctor_ledger()?
            .values()
            .any(|r| unfinished(&r.status)))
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
                    #[cfg(windows)]
                    lasso_state::CommitPhase::CandidatePartial => {
                        "doctor_persistence:CandidatePartial"
                    }
                    lasso_state::CommitPhase::CandidateRestaged => {
                        "doctor_persistence:CandidateRestaged"
                    }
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
    pub fn doctor_results(&self, scope: &str) -> Result<Vec<(String, DoctorResult)>> {
        ensure!(hex(scope), "invalid doctor result scope");
        Ok(self
            .doctor_ledger()?
            .into_iter()
            .filter(|(_, r)| r.scope == scope)
            .collect())
    }
    pub(super) fn doctor_history(&self, id: &str) -> Result<Vec<V>> {
        let records = self.doctor_ledger()?;
        ensure!(
            !records
                .values()
                .any(|r| r.service_id == id && r.status == "unknown_after_crash"),
            "doctor history contains unresolved custody"
        );
        Ok(records.values().filter(|r|r.service_id==id&&matches!(r.status.as_str(),"succeeded"|"failed"|"cancelled")).map(|r|json!({"kind":"doctor","at":r.finished_at,"ok":r.status=="succeeded","blocked":r.blocked,"stepSummary":{"total":r.completed_steps,"failed":r.failed_steps,"timedOut":r.timed_out_steps}})).collect())
    }
    pub fn begin_doctor(
        &mut self,
        revision: u64,
        id: &str,
        binding: &str,
        key: &str,
        scope: &str,
    ) -> Result<DoctorRun> {
        self.begin_doctor_claim(revision, id, binding, key, scope, None)
    }
    pub fn begin_doctor_operation(
        &mut self,
        revision: u64,
        id: &str,
        binding: &str,
        key: &str,
        scope: &str,
        claim: DoctorClaim,
    ) -> Result<DoctorRun> {
        ensure!(
            claim.valid()
                && claim.generation == revision
                && claim.definition_revision == self.inventory.digest,
            "stale doctor operation claim"
        );
        self.begin_doctor_claim(revision, id, binding, key, scope, Some(claim))
    }
    fn begin_doctor_claim(
        &mut self,
        revision: u64,
        id: &str,
        binding: &str,
        key: &str,
        scope: &str,
        claim: Option<DoctorClaim>,
    ) -> Result<DoctorRun> {
        ensure!(
            !self.blocked && revision == self.revision && hex(key) && hex(scope),
            "stale doctor request"
        );
        self.broker_effect_allowed()?;
        ensure!(
            self.restart_doctor_child_admitted(key, scope, claim.as_ref())?,
            "restart custody occupied"
        );
        let mut ledger = self.doctor_ledger()?;
        ensure!(
            !ledger.contains_key(key)
                && ledger.len() < 128
                && !ledger.values().any(|r| unfinished(&r.status)),
            "doctor work already admitted"
        );
        let prepared = self.prepare_doctor(id)?;
        if let Some(claim) = &claim {
            ensure!(
                !ledger.values().any(|r| r
                    .claim
                    .as_ref()
                    .is_some_and(|c| c.operation_id == claim.operation_id)),
                "doctor operation already admitted"
            );
        }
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
                claim,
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
        self.poll_doctor_authorized(run, &|| true)
    }
    pub(super) fn poll_doctor_authorized(
        &mut self,
        run: &mut DoctorRun,
        authorize: &dyn Fn() -> bool,
    ) -> Result<Option<DoctorResult>> {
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
        if self.broker_effect_allowed().is_err() {
            record.status = "failed".into();
            record.blocked = true;
            record.finished_at = stamp();
            self.commit_doctor(&ledger, "doctor_broker_refused")?;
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
        record.finished_at = stamp();
        self.commit_doctor(&ledger, "doctor_launch_intent")?;
        // The durable intent is not authority to launch. Both the original
        // actor grant and Broker must still hold at the process boundary.
        let authorized = authorize();
        let broker_allowed = self.broker_effect_allowed().is_ok();
        if !authorized || !broker_allowed {
            let record = ledger.get_mut(&run.key).unwrap();
            record.status = if broker_allowed {
                "cancelled"
            } else {
                "failed"
            }
            .into();
            record.blocked = !broker_allowed;
            record.finished_at = stamp();
            self.commit_doctor(&ledger, "doctor_launch_refused")?;
            return Ok(self.doctor_ledger()?.remove(&run.key));
        }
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
    Continue,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Declaration {
    #[serde(default, deserialize_with = "present")]
    enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    timeout_seconds: Option<u64>,
    #[serde(default, deserialize_with = "present")]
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
    #[serde(default, deserialize_with = "present")]
    timeout_seconds: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    failure_policy: Option<DoctorFailurePolicy>,
}
// Omitted options use defaults; explicit null is an invalid declaration.
fn present<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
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
        self.broker_effect_allowed()?;
        ensure!(
            !self
                .doctor_ledger()?
                .values()
                .any(|record| unfinished(&record.status)),
            "doctor work already admitted"
        );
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
                let mut file = fs::File::open(&program)?;
                native_header(&mut file)?;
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
            ensure!(step.env.len() <= 64, "doctor environment limit");
            for (key, value) in &step.env {
                ensure!(
                    !key.is_empty()
                        && key.len() <= 128
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                        && !key.starts_with("SERVICE_")
                        && !key.starts_with("LD_")
                        && !key.starts_with("DYLD_")
                        && !matches!(
                            key.as_str(),
                            "PATH" | "COMSPEC" | "SYSTEMROOT" | "HOME" | "USERPROFILE" | "LOCPATH"
                        ),
                    "unsupported doctor environment key"
                );
                ensure!(
                    value.len() <= 4096 && !value.contains('\0'),
                    "unsupported doctor environment value"
                );
            }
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
