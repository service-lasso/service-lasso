//! One explicitly granted restart; a standalone Doctor record grants no launch.
use super::*;
use chrono::{SecondsFormat, Utc};
use sha2::{Digest, Sha256};
const VERSION: u8 = 1;
pub(super) const READER_VERSION: u32 = 2;
pub(super) const KEY: &str = "restart-doctor-v1";
const MAX_ROWS: usize = 32;
const ROW_RESERVE: usize = 4096;
pub(super) type Ledger = BTreeMap<String, Record>;
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}
fn hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
fn opaque(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
    })
}
fn stamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RestartDoctorClaim {
    pub operation_id: String,
    pub plan_id: String,
    pub definition_revision: String,
    pub generation: u64,
    pub epoch: u64,
    pub expires_at: String,
}
impl RestartDoctorClaim {
    fn current(&self) -> bool {
        chrono::DateTime::parse_from_rfc3339(&self.expires_at)
            .is_ok_and(|expires| expires.with_timezone(&Utc) > Utc::now())
    }
    fn valid(&self) -> bool {
        opaque(&self.operation_id, "restart-doctor-operation-")
            && opaque(&self.plan_id, "restart-doctor-plan-")
            && hex(&self.definition_revision)
            && self.generation > 0
            && self.epoch > 0
            && self.expires_at.len() == 24
            && chrono::DateTime::parse_from_rfc3339(&self.expires_at).is_ok()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Prepared,
    Doctor,
    PreflightPassed,
    StopIntent,
    Stopped,
    LaunchIntent,
    Succeeded,
    Blocked,
    Cancelled,
    Failed,
    UnknownAfterCrash,
}
impl Phase {
    fn unfinished(self) -> bool {
        matches!(
            self,
            Self::Prepared
                | Self::Doctor
                | Self::PreflightPassed
                | Self::StopIntent
                | Self::Stopped
                | Self::LaunchIntent
                | Self::UnknownAfterCrash
        )
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Prior {
    pid: u32,
    lifetime: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Record {
    service: String,
    scope: String,
    request: String,
    binding: String,
    inputs: String,
    doctor_binding: String,
    claim: RestartDoctorClaim,
    prior: Option<Prior>,
    original_ports: Vec<std::net::SocketAddr>,
    desired: bool,
    suspended: bool,
    child_generation: u64,
    child_admitted: bool,
    phase: Phase,
    created_at: String,
    updated_at: String,
    capacity: String,
}
fn validate_selection(ports: &[std::net::SocketAddr]) -> Result<()> {
    ensure!(
        ports.len() <= 256
            && ports.iter().all(|p| p.ip().is_loopback() && p.port() != 0)
            && ports.iter().collect::<BTreeSet<_>>().len() == ports.len(),
        "invalid restart port observation"
    );
    Ok(())
}
pub(super) fn settled(workspace: &Workspace, marker: Option<u8>) -> Result<bool> {
    Ok(load(workspace, marker)?
        .values()
        .all(|row| !row.phase.unfinished()))
}
fn reserve(record: &mut Record) -> Result<()> {
    record.capacity.clear();
    if record.phase.unfinished() {
        let n = serde_json::to_vec(record)?.len();
        ensure!(n <= ROW_RESERVE, "restart record limit");
        record.capacity = "x".repeat(ROW_RESERVE - n);
    }
    Ok(())
}
pub(super) fn load(ws: &Workspace, marker: Option<u8>) -> Result<Ledger> {
    let document = ws.read(KEY)?;
    let minimum = if marker.is_some() {
        ws.snapshot()?.minimum_reader_version()
    } else {
        1
    };
    decode(document, marker, minimum)
}
fn decode(document: Option<V>, marker: Option<u8>, minimum: u32) -> Result<Ledger> {
    if marker.is_none() {
        ensure!(document.is_none(), "unadmitted restart journal");
        return Ok(BTreeMap::new());
    }
    ensure!(
        marker == Some(VERSION),
        "unsupported restart journal version"
    );
    ensure!(minimum >= READER_VERSION, "missing restart reader fence");
    let rows: Ledger = serde_json::from_value(document.context("missing restart journal")?)?;
    ensure!(
        !rows.is_empty() && rows.len() <= MAX_ROWS,
        "restart journal count"
    );
    ensure!(
        serde_json::to_vec(&rows)?.len() <= 65536,
        "restart journal bytes"
    );
    let mut operations = BTreeSet::new();
    let mut active = 0;
    for (key, row) in &rows {
        part(&row.service)?;
        ensure!(
            hex(key)
                && hex(&row.scope)
                && hex(&row.request)
                && hex(&row.binding)
                && hex(&row.inputs)
                && row.doctor_binding.strip_prefix("doctor-").is_some_and(hex),
            "invalid restart record digest"
        );
        ensure!(row.claim.valid(), "invalid restart claim");
        validate_selection(&row.original_ports)?;
        ensure!(
            row.child_generation
                == row
                    .claim
                    .generation
                    .checked_add(1)
                    .context("restart generation exhausted")?,
            "invalid restart child generation"
        );
        ensure!(
            operations.insert(&row.claim.operation_id),
            "duplicate restart operation"
        );
        ensure!(
            hash(&(
                row.inputs.clone(),
                &row.prior,
                &row.original_ports,
                row.suspended
            ))? == row.binding,
            "restart commitment changed"
        );
        ensure!(
            row.created_at.len() == 24
                && row.updated_at.len() == 24
                && chrono::DateTime::parse_from_rfc3339(&row.created_at).is_ok()
                && chrono::DateTime::parse_from_rfc3339(&row.updated_at).is_ok(),
            "invalid restart timestamp"
        );
        ensure!(
            row.prior
                .as_ref()
                .is_none_or(|p| p.pid > 0 && p.lifetime > 0)
                && row.prior.is_some() == row.desired
                && (!row.desired || !row.suspended),
            "invalid restart prior intent"
        );
        let mut expected = row.clone();
        reserve(&mut expected)?;
        ensure!(
            row.capacity == expected.capacity,
            "invalid restart reservation"
        );
        if row.phase.unfinished() {
            active += 1;
        }
    }
    ensure!(active <= 1, "overlapping restart custody");
    Ok(rows)
}
fn child_key(key: &str) -> Result<String> {
    hash(&("restart-doctor-child-v1", key))
}
fn child_scope(record: &Record, key: &str) -> Result<String> {
    hash(&(
        "restart-doctor-child-scope-v1",
        &record.scope,
        key,
        &record.claim.definition_revision,
    ))
}
fn child_claim(record: &Record) -> Result<DoctorClaim> {
    Ok(DoctorClaim {
        request: hash(&(
            "restart-doctor-child-request-v1",
            &record.request,
            &record.binding,
        ))?,
        plan_id: format!(
            "doctor-plan-{}",
            record
                .claim
                .plan_id
                .strip_prefix("restart-doctor-plan-")
                .unwrap()
        ),
        operation_id: format!(
            "doctor-operation-{}",
            record
                .claim
                .operation_id
                .strip_prefix("restart-doctor-operation-")
                .unwrap()
        ),
        correlation_id: record
            .claim
            .operation_id
            .strip_prefix("restart-doctor-operation-")
            .unwrap()
            .into(),
        definition_revision: record.claim.definition_revision.clone(),
        generation: record.child_generation,
        epoch: record.claim.epoch,
        expires_at: record.claim.expires_at.clone(),
    })
}
pub struct RestartDoctorRun {
    key: String,
    child: Option<DoctorRun>,
    cancelled: bool,
}
impl RestartDoctorRun {
    pub fn request_cancel(&mut self) {
        self.cancelled = true;
        if let Some(child) = self.child.as_mut() {
            child.request_cancel();
        }
    }
}
#[derive(Clone)]
pub struct RestartDoctorResult {
    pub operation_id: String,
    pub service_id: String,
    pub definition_revision: String,
    pub generation: u64,
    pub epoch: u64,
    pub created_at: String,
    pub updated_at: String,
    pub expires_at: String,
    pub status: String,
}
fn result(row: &Record) -> RestartDoctorResult {
    RestartDoctorResult {
        operation_id: row.claim.operation_id.clone(),
        service_id: row.service.clone(),
        definition_revision: row.claim.definition_revision.clone(),
        generation: row.claim.generation,
        epoch: row.claim.epoch,
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
        expires_at: row.claim.expires_at.clone(),
        status: match row.phase {
            Phase::Succeeded => "succeeded",
            Phase::Cancelled => "cancelled",
            Phase::Blocked | Phase::Failed => "failed",
            Phase::UnknownAfterCrash => "unknown_after_crash",
            _ => "running",
        }
        .into(),
    }
}
pub(super) struct LaunchAdmission<'a> {
    pub key: &'a str,
    pub authorize: &'a dyn Fn() -> bool,
}
impl Runtime {
    pub fn restart_doctor_busy(&self) -> bool {
        self.restart_doctors.values().any(|r| r.phase.unfinished())
    }
    pub(super) fn restart_doctor_holds(&self, id: &str) -> bool {
        self.restart_doctors
            .values()
            .any(|r| r.service == id && r.phase.unfinished())
    }
    pub(super) fn restart_doctor_child_admitted(
        &self,
        key: &str,
        scope: &str,
        claim: Option<&DoctorClaim>,
    ) -> Result<bool> {
        if !self.restart_doctor_busy() {
            return Ok(true);
        }
        for (parent, row) in &self.restart_doctors {
            if row.phase == Phase::Prepared
                && child_key(parent)? == key
                && child_scope(row, parent)? == scope
                && claim.is_some_and(|actual| {
                    serde_json::to_value(actual).ok()
                        == serde_json::to_value(child_claim(row).unwrap()).ok()
                })
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn validate_restart_doctor_links(&self) -> Result<()> {
        Self::validate_links(&self.restart_doctors, |key, scope| {
            self.doctor_result(key, scope)
        })
    }
    fn validate_links(
        rows: &Ledger,
        lookup: impl Fn(&str, &str) -> Result<Option<DoctorResult>>,
    ) -> Result<()> {
        for (key, row) in rows {
            let child = lookup(&child_key(key)?, &child_scope(row, key)?)?;
            let Some(child) = child else {
                ensure!(
                    !row.child_admitted
                        && matches!(
                            row.phase,
                            Phase::Prepared
                                | Phase::Failed
                                | Phase::Cancelled
                                | Phase::UnknownAfterCrash
                        ),
                    "missing linked Doctor claim"
                );
                continue;
            };
            ensure!(
                child.service_id == row.service
                    && child.binding == row.doctor_binding
                    && child.scope == child_scope(row, key)?
                    && child.claim.as_ref().map(serde_json::to_value).transpose()?
                        == Some(serde_json::to_value(child_claim(row)?)?),
                "linked Doctor claim changed"
            );
            ensure!(
                row.child_admitted
                    || matches!(row.phase, Phase::Prepared | Phase::UnknownAfterCrash),
                "unexpected Doctor child"
            );
            if matches!(
                row.phase,
                Phase::PreflightPassed
                    | Phase::StopIntent
                    | Phase::Stopped
                    | Phase::LaunchIntent
                    | Phase::Succeeded
            ) {
                ensure!(
                    child.status == "succeeded" && !child.blocked,
                    "restart has no successful preflight"
                );
            }
            if !row.phase.unfinished() {
                ensure!(
                    !matches!(
                        child.status.as_str(),
                        "prepared" | "running" | "unknown_after_crash"
                    ),
                    "terminal restart has unresolved Doctor child"
                );
            }
            if row.phase == Phase::Blocked {
                ensure!(
                    child.status == "failed" && child.blocked,
                    "invalid blocked restart"
                );
            }
        }
        Ok(())
    }
    pub(super) fn recover_restart_doctors(&mut self) -> Result<bool> {
        let unresolved = self.restart_doctor_busy();
        if !unresolved {
            let held: Vec<_> = self
                .restart_doctors
                .values()
                .map(|r| r.service.clone())
                .collect();
            let mut changed = false;
            for id in held {
                if self.saved.desired.remove(&id) {
                    self.saved.suspended.insert(id);
                    changed = true;
                }
            }
            if changed {
                self.persist("restart_doctor_resume_requires_grant", None)?;
            }
            return Ok(false);
        }
        let keys: Vec<_> = self.restart_doctors.keys().cloned().collect();
        let mut changed = false;
        for key in keys {
            let mut row = self.restart_doctors[&key].clone();
            if !row.phase.unfinished() {
                continue;
            }
            let child = self
                .doctor_result(&child_key(&key)?, &child_scope(&row, &key)?)?
                .is_some();
            let intent = self.saved.desired.remove(&row.service)
                | self.saved.suspended.insert(row.service.clone());
            if row.phase != Phase::UnknownAfterCrash || row.child_admitted != child || intent {
                row.child_admitted = child;
                row.phase = Phase::UnknownAfterCrash;
                row.updated_at = stamp();
                reserve(&mut row)?;
                self.restart_doctors.insert(key, row);
                changed = true;
            }
        }
        self.fresh_startup = false;
        if changed {
            self.persist("restart_doctor_recovered_uncertain", None)?;
        }
        Ok(true)
    }
    fn restart_absent(&self, id: &str) -> Result<()> {
        ensure!(
            !self.live.contains_key(id)
                && !self.saved.owners.contains_key(id)
                && !self.retry.contains_key(id),
            "restart owner not absent"
        );
        let service = self.base.join("run").join(id);
        plain(&service, true)?;
        let lock = service.join("custody.lock");
        match fs::symlink_metadata(&lock) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
            Ok(_) => plain(&lock, false)?,
        }
        let file = fs::OpenOptions::new().read(true).write(true).open(lock)?;
        file.try_lock()
            .map_err(|_| anyhow::anyhow!("restart custody held"))?;
        ensure!(file.metadata()?.len() == 0, "restart teardown unconfirmed");
        Ok(())
    }
    fn restart_prior(&mut self, id: &str) -> Result<Option<Prior>> {
        if let Some(live) = self.live.get_mut(id) {
            let state = live.process.status()?;
            ensure!(
                state.running
                    && self.saved.owners.get(id) == Some(&state.pid)
                    && self.saved.desired.contains(id)
                    && !self.retry.contains_key(id)
                    && !self.saved.suspended.contains(id),
                "unstable restart owner"
            );
            return Ok(Some(Prior {
                pid: state.pid,
                lifetime: *self
                    .saved
                    .launches
                    .get(id)
                    .context("missing restart lifetime")?,
            }));
        }
        self.restart_absent(id)?;
        ensure!(!self.saved.desired.contains(id), "pending restart intent");
        Ok(None)
    }
    fn restart_inputs(&self, id: &str) -> Result<(String, String)> {
        part(id)?;
        self.broker_effect_allowed()?;
        self.validate_current()?;
        ensure!(!self.blocked, "workspace requires recovery");
        let m = self
            .inventory
            .services
            .get(id)
            .context("unknown restart service")?;
        ensure!(
            m["role"] != "provider" && self.inventory.order(id)? == [id],
            "restart dependencies unsupported"
        );
        for other in self.inventory.services.keys().filter(|s| s.as_str() != id) {
            ensure!(
                !self.inventory.order(other)?.iter().any(|s| s == id),
                "restart dependents unsupported"
            );
        }
        ensure!(m["autostart"] != true, "restart autostart unsupported");
        validate_service_policy_with_doctor(m)?;
        let doctor = self.doctor_binding(id)?;
        let cfg = self.config_for_ports(id, None)?;
        ensure!(
            m.get("artifact").is_none() || self.saved.installed.contains_key(id),
            "restart installation required"
        );
        let (program, args) = self.command(id)?;
        let file = fs::File::open(&program)?;
        let length = file.metadata()?.len();
        ensure!(
            file.metadata()?.is_file() && length <= 32 * 1024 * 1024,
            "restart executable digest limit"
        );
        let mut bytes = Vec::new();
        use std::io::Read;
        file.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == length,
            "restart executable changed during digest"
        );
        let env = self.broker_environment(id, &cfg.env)?;
        Ok((
            hash(&(
                "restart-doctor-inputs-v1",
                &self.workspace_root,
                &self.inventory.digest,
                id,
                &doctor,
                program,
                args,
                env,
                &cfg.ports,
                self.saved.installed.get(id),
                format!("{:x}", Sha256::digest(bytes)),
            ))?,
            doctor,
        ))
    }
    pub fn restart_doctor_binding(&mut self, id: &str) -> Result<String> {
        ensure!(
            !self.restart_doctor_busy()
                && !self.doctor_custody_occupied()?
                && self.setup_task.is_none()
                && !self
                    .inventory
                    .services
                    .keys()
                    .any(|id| self.command_occupies_service(id)),
            "effect custody occupied"
        );
        self.audit_ready()?;
        ensure!(
            self.inbox.admits(2),
            "restart notification capacity unavailable"
        );
        let (inputs, _) = self.restart_inputs(id)?;
        let prior = self.restart_prior(id)?;
        let config = self.config_for_run(id)?;
        validate_selection(&config.ports)?;
        self.verify_run(id, &config)?;
        hash(&(
            inputs,
            prior,
            &config.ports,
            self.saved.suspended.contains(id),
        ))
    }
    fn commit_restart_phase(&mut self, key: &str, phase: Phase, event: &str) -> Result<()> {
        let row = self
            .restart_doctors
            .get_mut(key)
            .context("restart claim missing")?;
        row.phase = phase;
        row.updated_at = stamp();
        reserve(row)?;
        let out = self.persist(event, None);
        if out.is_err() {
            self.blocked = true;
        }
        out
    }
    #[allow(clippy::too_many_arguments)]
    pub fn begin_restart_doctor(
        &mut self,
        id: &str,
        binding: &str,
        key: &str,
        scope: &str,
        request: &str,
        claim: RestartDoctorClaim,
        authorize: &dyn Fn() -> bool,
    ) -> Result<RestartDoctorRun> {
        ensure!(
            authorize()
                && hex(key)
                && hex(scope)
                && hex(request)
                && claim.valid()
                && claim.generation == self.revision
                && claim.definition_revision == self.inventory.digest
                && claim.current(),
            "stale restart authority"
        );
        ensure!(
            self.restart_doctors.len() < MAX_ROWS
                && !self.restart_doctors.contains_key(key)
                && !self
                    .restart_doctors
                    .values()
                    .any(|r| r.claim.operation_id == claim.operation_id),
            "restart claim capacity or replay"
        );
        ensure!(
            !self.restart_doctor_busy()
                && !self.doctor_custody_occupied()?
                && self.setup_task.is_none()
                && !self
                    .inventory
                    .services
                    .keys()
                    .any(|id| self.command_occupies_service(id)),
            "effect custody occupied"
        );
        self.audit_ready()?;
        ensure!(
            self.inbox.admits(2),
            "restart notification capacity unavailable"
        );
        let (inputs, doctor_binding) = self.restart_inputs(id)?;
        let prior = self.restart_prior(id)?;
        let config = self.config_for_run(id)?;
        validate_selection(&config.ports)?;
        self.verify_run(id, &config)?;
        ensure!(
            hash(&(
                inputs.clone(),
                &prior,
                &config.ports,
                self.saved.suspended.contains(id)
            ))? == binding
                && authorize()
                && claim.current(),
            "restart source or authority changed"
        );
        let at = stamp();
        let mut record = Record {
            service: id.into(),
            scope: scope.into(),
            request: request.into(),
            binding: binding.into(),
            inputs,
            doctor_binding,
            claim: claim.clone(),
            prior,
            original_ports: config.ports,
            desired: self.saved.desired.contains(id),
            suspended: self.saved.suspended.contains(id),
            child_generation: self
                .revision
                .checked_add(1)
                .context("restart generation exhausted")?,
            child_admitted: false,
            phase: Phase::Prepared,
            created_at: at.clone(),
            updated_at: at,
            capacity: String::new(),
        };
        reserve(&mut record)?;
        let mut projected = self.workspace.snapshot()?;
        let mut ledger = self.restart_doctors.clone();
        ledger.insert(key.into(), record);
        ensure!(
            serde_json::to_vec(&ledger)?.len() <= 65536,
            "restart journal capacity"
        );
        projected
            .documents
            .insert(KEY.into(), serde_json::to_value(&ledger)?);
        ensure!(
            projected.documents.len() < 128
                && serde_json::to_vec(&projected)?.len().saturating_add(32768)
                    <= lasso_state::MAX_NATIVE_BYTES,
            "restart terminal capacity"
        );
        self.restart_doctors = ledger;
        self.saved.restart_doctor_epoch = Some(VERSION);
        self.saved.suspended.insert(id.into());
        self.persist("restart_doctor_prepared", Some(id))?;
        let mut run = RestartDoctorRun {
            key: key.into(),
            child: None,
            cancelled: false,
        };
        if !authorize() || !claim.current() {
            self.finish_restart(key, Phase::Cancelled)?;
            return Ok(run);
        }
        let row = self.restart_doctors[key].clone();
        let child = self.begin_doctor_operation(
            self.revision,
            id,
            &row.doctor_binding,
            &child_key(key)?,
            &child_scope(&row, key)?,
            child_claim(&row)?,
        );
        match child {
            Ok(child) => {
                run.child = Some(child);
                self.restart_doctors.get_mut(key).unwrap().child_admitted = true;
                self.commit_restart_phase(key, Phase::Doctor, "restart_doctor_child_admitted")?;
            }
            Err(_) => {
                self.finish_restart(key, Phase::Failed)?;
            }
        }
        Ok(run)
    }
    fn prior_matches(&mut self, row: &Record) -> Result<bool> {
        match &row.prior {
            Some(prior) => {
                let Some(live) = self.live.get_mut(&row.service) else {
                    return Ok(false);
                };
                let state = live.process.status()?;
                Ok(state.running
                    && state.pid == prior.pid
                    && self.saved.owners.get(&row.service) == Some(&prior.pid)
                    && self.saved.launches.get(&row.service) == Some(&prior.lifetime))
            }
            None => Ok(self.restart_absent(&row.service).is_ok()),
        }
    }
    fn finish_restart(&mut self, key: &str, mut phase: Phase) -> Result<RestartDoctorResult> {
        let row = self.restart_doctors[key].clone();
        if matches!(phase, Phase::Cancelled | Phase::Blocked | Phase::Failed)
            && matches!(
                row.phase,
                Phase::Prepared | Phase::Doctor | Phase::PreflightPassed | Phase::StopIntent
            )
        {
            if self.prior_matches(&row)? {
                if row.desired {
                    self.saved.desired.insert(row.service.clone());
                } else {
                    self.saved.desired.remove(&row.service);
                }
                if row.suspended {
                    self.saved.suspended.insert(row.service.clone());
                } else {
                    self.saved.suspended.remove(&row.service);
                }
            } else {
                let original = row.prior.as_ref().is_some_and(|prior| {
                    self.saved.owners.get(&row.service) == Some(&prior.pid)
                        && self.saved.launches.get(&row.service) == Some(&prior.lifetime)
                        && self
                            .live
                            .get_mut(&row.service)
                            .and_then(|live| live.process.status().ok())
                            .is_some_and(|state| state.pid == prior.pid)
                });
                if original
                    && self.terminate(&row.service).is_ok()
                    && self.restart_absent(&row.service).is_ok()
                {
                    phase = Phase::Failed;
                    self.saved.desired.remove(&row.service);
                    self.saved.suspended.insert(row.service.clone());
                } else {
                    phase = Phase::UnknownAfterCrash;
                }
            }
        } else if phase != Phase::Succeeded {
            self.saved.desired.remove(&row.service);
            self.saved.suspended.insert(row.service.clone());
        }
        let current = self.restart_doctors.get_mut(key).unwrap();
        current.phase = phase;
        current.updated_at = stamp();
        reserve(current)?;
        if let Err(error) =
            self.record_effect_state(&row.service, "restart", key, phase == Phase::Succeeded)
        {
            self.blocked = true;
            return Err(error);
        }
        if phase == Phase::UnknownAfterCrash {
            self.blocked = true;
        }
        Ok(result(&self.restart_doctors[key]))
    }
    pub fn poll_restart_doctor(
        &mut self,
        run: &mut RestartDoctorRun,
        epoch: u64,
        authorize: &dyn Fn() -> bool,
    ) -> Result<Option<RestartDoctorResult>> {
        ensure!(!self.blocked, "restart recovery required");
        let row = self
            .restart_doctors
            .get(&run.key)
            .context("restart claim missing")?
            .clone();
        if !row.phase.unfinished() {
            return Ok(Some(result(&row)));
        }
        if !authorize() || !row.claim.current() || epoch != row.claim.epoch {
            run.request_cancel();
        }
        match row.phase {
            Phase::Doctor => {
                if !self.prior_matches(&row)? {
                    run.request_cancel();
                }
                let child = run.child.as_mut().context("restart child owner missing")?;
                let Some(outcome) = self.poll_doctor(child)? else {
                    return Ok(None);
                };
                run.child = None;
                if outcome.status == "unknown_after_crash" {
                    return Ok(Some(
                        self.finish_restart(&run.key, Phase::UnknownAfterCrash)?,
                    ));
                }
                if run.cancelled || outcome.status == "cancelled" {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Cancelled)?));
                }
                if outcome.status != "succeeded" || outcome.blocked {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Blocked)?));
                }
                self.commit_restart_phase(
                    &run.key,
                    Phase::PreflightPassed,
                    "restart_doctor_preflight_passed",
                )?;
                Ok(None)
            }
            Phase::PreflightPassed => {
                if run.cancelled {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Cancelled)?));
                }
                if self
                    .restart_original_inputs(&row)
                    .map_or(true, |(inputs, _)| inputs != row.inputs)
                    || !self.prior_matches(&row)?
                {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Failed)?));
                }
                if !authorize() || !row.claim.current() {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Cancelled)?));
                }
                self.commit_restart_phase(
                    &run.key,
                    Phase::StopIntent,
                    "restart_doctor_stop_intent",
                )?;
                if !self
                    .restart_original_inputs(&row)
                    .is_ok_and(|(inputs, _)| inputs == row.inputs)
                {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Failed)?));
                }
                if !authorize() || !row.claim.current() {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Cancelled)?));
                }
                if row.prior.is_some() && self.terminate(&row.service).is_err() {
                    return Ok(Some(
                        self.finish_restart(&run.key, Phase::UnknownAfterCrash)?,
                    ));
                }
                self.restart_absent(&row.service)?;
                self.saved.desired.remove(&row.service);
                self.commit_restart_phase(&run.key, Phase::Stopped, "restart_doctor_stopped")?;
                Ok(None)
            }
            Phase::Stopped => {
                if run.cancelled
                    || !authorize()
                    || !row.claim.current()
                    || self
                        .restart_original_inputs(&row)
                        .map_or(true, |(inputs, _)| inputs != row.inputs)
                {
                    return Ok(Some(self.finish_restart(&run.key, Phase::Failed)?));
                }
                self.restart_absent(&row.service)?;
                self.commit_restart_phase(
                    &run.key,
                    Phase::LaunchIntent,
                    "restart_doctor_launch_intent",
                )?;
                let admitted = LaunchAdmission {
                    key: &run.key,
                    authorize,
                };
                if let Err(_error) = self.try_launch_with_doctor(
                    &row.service,
                    row.prior.is_some(),
                    false,
                    Some(&admitted),
                ) {
                    if self.terminate(&row.service).is_err()
                        || self.restart_absent(&row.service).is_err()
                    {
                        return Ok(Some(
                            self.finish_restart(&run.key, Phase::UnknownAfterCrash)?,
                        ));
                    }
                    return Ok(Some(self.finish_restart(&run.key, Phase::Failed)?));
                }
                self.saved.desired.insert(row.service.clone());
                self.saved.suspended.remove(&row.service);
                self.saved.attempts.remove(&row.service);
                Ok(Some(self.finish_restart(&run.key, Phase::Succeeded)?))
            }
            _ => bail!("unresumable restart phase"),
        }
    }
    fn restart_original_inputs(&self, row: &Record) -> Result<(String, String)> {
        let config = self.config_for_ports(&row.service, Some(&row.original_ports))?;
        ensure!(
            config.ports == row.original_ports,
            "original restart selection changed"
        );
        self.verify_run(&row.service, &config)?;
        self.restart_inputs(&row.service)
    }
    pub(super) fn verify_restart_launch(
        &self,
        id: &str,
        admission: &LaunchAdmission<'_>,
        selected: Option<&Config>,
    ) -> Result<()> {
        let row = self
            .restart_doctors
            .get(admission.key)
            .context("restart launch claim missing")?;
        ensure!(
            (admission.authorize)()
                && row.claim.current()
                && row.service == id
                && row.phase == Phase::LaunchIntent
                && self.restart_inputs(id)?.0 == row.inputs,
            "restart launch binding changed"
        );
        if let Some(config) = selected {
            self.verify_run(id, config)?;
        } else {
            self.restart_original_inputs(row)?;
        }
        self.restart_absent(id)?;
        self.broker_effect_allowed()?;
        ensure!(
            (admission.authorize)() && row.claim.current(),
            "restart authority changed"
        );
        Ok(())
    }
    pub fn restart_doctor_result(
        &self,
        key: &str,
        scope: &str,
        request: &str,
    ) -> Result<Option<RestartDoctorResult>> {
        ensure!(
            !self.blocked && hex(key) && hex(scope) && hex(request),
            "restart result unavailable"
        );
        let ledger = load(&self.workspace, self.saved.restart_doctor_epoch)?;
        let Some(row) = ledger.get(key) else {
            return Ok(None);
        };
        ensure!(
            row.scope == scope && row.request == request,
            "restart replay conflict"
        );
        Ok(Some(result(row)))
    }
    pub fn restart_doctor_operation(
        &self,
        scope: &str,
        id: &str,
    ) -> Result<Option<RestartDoctorResult>> {
        ensure!(!self.blocked && hex(scope), "restart result unavailable");
        let ledger = load(&self.workspace, self.saved.restart_doctor_epoch)?;
        Ok(ledger
            .values()
            .find(|r| r.scope == scope && r.claim.operation_id == id)
            .map(result))
    }
}

/// Read-only bounded evidence. Successful inspection never authorizes selection.
pub fn inspect_settled_doctors(snapshot: &lasso_state::Snapshot) -> Result<()> {
    ensure!(
        snapshot.minimum_reader_version() <= READER_VERSION,
        "unadmitted reconciliation reader requirement"
    );
    let docs = &snapshot.documents;
    let saved: Saved = docs
        .get(super::KEY)
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    ensure!(
        saved.restart_doctor_epoch.is_some()
            == (snapshot.minimum_reader_version() == READER_VERSION),
        "inconsistent restart reader requirement"
    );
    let rows = decode(
        docs.get(KEY).cloned(),
        saved.restart_doctor_epoch,
        snapshot.minimum_reader_version(),
    )?;
    let doctors = Runtime::decode_doctors(docs.get(doctor::KEY).cloned(), snapshot.generation)?;
    ensure!(
        doctors.values().all(|r| !doctor::unfinished(&r.status)),
        "unsettled Doctor"
    );
    ensure!(
        rows.values()
            .all(|r| !r.phase.unfinished() && r.child_generation < snapshot.generation),
        "unsettled restart"
    );
    Runtime::validate_links(&rows, |key, _| Ok(doctors.get(key).cloned()))
}

#[test]
fn settled_doctor_inspection_never_admits_reconciliation_even_without_a_marker() {
    let mut value = serde_json::to_value(lasso_state::Snapshot::default()).unwrap();
    value["minimumReaderVersion"] = json!(3);
    let snapshot: lasso_state::Snapshot = serde_json::from_value(value).unwrap();
    assert!(inspect_settled_doctors(&snapshot).is_err());
    inspect_settled_doctors(&lasso_state::Snapshot::default()).unwrap();
}
