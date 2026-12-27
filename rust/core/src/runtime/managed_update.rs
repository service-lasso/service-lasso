//! Explicit single-target managed update; never caller-controlled process custody.
use super::*;
use sha2::{Digest, Sha256};
#[derive(Clone, Copy)]
pub struct ManagedUpdateOptions {
    pub force: bool,
    pub restart: bool,
}
pub(super) const KEY: &str = "managed-updates-v1";
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Prepared,
    Refused,
    Stopped,
    Installed,
    Restarting,
    Succeeded,
    Restored,
    Failed,
    Uncertain,
}
impl Phase {
    fn terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Restored | Self::Failed | Self::Uncertain | Self::Refused
        )
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    target: String,
    binding: String,
    request: String,
    owner: u32,
    lifetime: u64,
    prior: String,
    candidate: String,
    restart: bool,
    force: bool,
    phase: Phase,
}
fn hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(super) fn load(ws: &Workspace) -> Result<BTreeMap<String, Record>> {
    decode(ws.read(KEY)?)
}
pub(super) fn inspect(document: Option<V>) -> Result<()> {
    let rows = decode(document)?;
    ensure!(
        rows.values()
            .all(|r| r.phase.terminal() && r.phase != Phase::Uncertain),
        "unsettled managed update"
    );
    Ok(())
}
fn decode(document: Option<V>) -> Result<BTreeMap<String, Record>> {
    let rows: BTreeMap<String, Record> = document
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    ensure!(rows.len() <= 128, "managed update limit");
    for (key, record) in &rows {
        part(&record.target)?;
        ensure!(
            record.owner > 0 && record.lifetime > 0,
            "invalid managed owner binding"
        );
        ensure!(
            hex(key)
                && hex(&record.binding)
                && hex(&record.request)
                && hex(&record.prior)
                && hex(&record.candidate),
            "invalid managed update binding"
        );
    }
    Ok(rows)
}
impl Runtime {
    /// The HTTP owner must separately bind Admin identity and lifecycle effects.
    pub fn managed_update_binding(
        &mut self,
        id: &str,
        force: bool,
        restart: bool,
    ) -> Result<String> {
        self.broker_effect_allowed()?;
        self.audit_ready()?;
        ensure!(
            !self.doctor_custody_occupied()?
                && !self
                    .inventory
                    .services
                    .keys()
                    .any(|id| self.command_occupies_service(id)),
            "effect custody occupied"
        );
        self.validate_current()?;
        ensure!(
            !self.blocked && self.inbox.admits(4),
            "managed update capacity unavailable"
        );
        ensure!(
            !self.managed_updates.values().any(|r| !r.phase.terminal()),
            "managed update busy"
        );
        ensure!(
            self.inventory.order(id)? == [id],
            "managed update dependencies unsupported"
        );
        for other in self
            .inventory
            .services
            .keys()
            .filter(|key| key.as_str() != id)
        {
            ensure!(
                !self.inventory.order(other)?.iter().any(|key| key == id),
                "managed update dependents unsupported"
            );
        }
        ensure!(
            self.saved.desired.contains(id)
                && !self.retry.contains_key(id)
                && !self.saved.suspended.contains(id),
            "managed update requires stable desired owner"
        );
        let content = self.managed_release_content(id, force)?;
        let live = self
            .live
            .get_mut(id)
            .context("managed update requires owned process")?;
        let status = live.process.status()?;
        ensure!(
            status.running && self.saved.owners.get(id) == Some(&status.pid),
            "managed update process lifetime changed"
        );
        ensure!(
            self.saved.launches.get(id).is_some_and(|n| *n < u64::MAX),
            "managed update lifetime exhausted"
        );
        Ok(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                id,
                content,
                status.pid,
                self.saved.launches.get(id),
                force,
                restart
            ))?)
        ))
    }
    pub fn managed_update_result(&self, key: &str, id: &str, binding: &str) -> Result<Option<V>> {
        ensure!(hex(key) && hex(binding), "invalid managed update key");
        ensure!(!self.blocked, "managed owner requires recovery");
        let committed = load(&self.workspace)?;
        let Some(record) = committed.get(key) else {
            return Ok(None);
        };
        ensure!(record.phase.terminal(), "managed outcome not committed");
        ensure!(
            record.target == id && record.binding == binding,
            "managed update replay conflict"
        );
        let restarted = if record.phase == Phase::Uncertain {
            V::Null
        } else {
            json!(record.restart && matches!(record.phase, Phase::Succeeded | Phase::Restored))
        };
        Ok(Some(
            json!({"serviceId":id,"status":record.phase,"restarted":restarted}),
        ))
    }
    pub fn managed_request_result(&self, key: &str, id: &str, request: &str) -> Result<Option<V>> {
        ensure!(hex(key) && hex(request), "invalid managed request binding");
        ensure!(!self.blocked, "managed owner requires recovery");
        let committed = load(&self.workspace)?;
        let Some(record) = committed.get(key) else {
            return Ok(None);
        };
        ensure!(
            record.target == id && record.request == request,
            "managed request replay conflict"
        );
        ensure!(
            record.phase != Phase::Uncertain,
            "uncertain managed operation cannot replay"
        );
        self.managed_update_result(key, id, &record.binding)
    }
    /// Trusted native callers admit authority before invoking. HTTP uses the
    /// checked entry to retain live actor authority across each new effect.
    pub fn apply_managed_update(
        &mut self,
        revision: u64,
        key: &str,
        id: &str,
        binding: &str,
        request: &str,
        options: ManagedUpdateOptions,
    ) -> Result<V> {
        self.apply_managed_update_checked(revision, key, id, binding, request, options, &|| true)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn apply_managed_update_checked(
        &mut self,
        revision: u64,
        key: &str,
        id: &str,
        binding: &str,
        request: &str,
        options: ManagedUpdateOptions,
        authorize: &dyn Fn() -> bool,
    ) -> Result<V> {
        ensure!(authorize(), "managed authority changed");
        let ManagedUpdateOptions { force, restart } = options;
        self.broker_effect_allowed()?;
        ensure!(hex(request), "invalid managed request binding");
        if let Some(record) = self.managed_updates.get(key) {
            ensure!(
                record.force == force
                    && record.restart == restart
                    && record.request == request
                    && record.phase != Phase::Uncertain,
                "managed replay input conflict"
            );
        }
        if let Some(result) = self.managed_update_result(key, id, binding)? {
            return Ok(result);
        }
        ensure!(
            revision == self.revision && self.managed_updates.len() < 128,
            "stale managed update approval or capacity"
        );
        ensure!(
            self.managed_update_binding(id, force, restart)? == binding,
            "managed update input drift"
        );
        let (prior, candidate) = self.managed_release_content(id, force)?;
        let owner = self
            .live
            .get_mut(id)
            .context("managed owner missing")?
            .process
            .status()?;
        ensure!(owner.running, "managed owner exited");
        let lifetime = *self
            .saved
            .launches
            .get(id)
            .context("managed lifetime missing")?;
        let record = Record {
            owner: owner.pid,
            lifetime,
            target: id.into(),
            binding: binding.into(),
            request: request.into(),
            prior,
            candidate,
            restart,
            force,
            phase: Phase::Prepared,
        };
        // Reserve final-ledger, snapshot, audit and notification growth across
        // the actual workspace before touching the prior live owner.
        let mut projected = self.workspace.snapshot()?;
        let mut ledger = self.managed_updates.clone();
        ledger.insert(key.into(), record.clone());
        projected
            .documents
            .insert(KEY.into(), serde_json::to_value(&ledger)?);
        ensure!(
            projected.documents.len() < 128
                && serde_json::to_vec(&projected)?.len().saturating_add(65536)
                    <= lasso_state::MAX_NATIVE_BYTES,
            "managed rollback capacity unavailable"
        );
        self.managed_updates.insert(key.into(), record);
        self.saved.desired.remove(id);
        self.saved.suspended.insert(id.into());
        self.persist("managed_prepared", Some(id))?;
        // stop_targets can release unrelated orphans: use the one owned handle.
        if !authorize()
            || self
                .broker_effect_allowed()
                .and_then(|_| self.validate_current())
                .is_err()
            || !authorize()
        {
            return self.refuse_managed_before_stop(key, id, binding);
        }
        if self.terminate(id).is_err() {
            return self.finish_managed(key, id, binding, Phase::Uncertain, "managed_uncertain");
        }
        self.managed_phase(key, Phase::Stopped, "managed_stopped")?;
        if !authorize() {
            return self.finish_managed(
                key,
                id,
                binding,
                Phase::Failed,
                "managed_authority_refused",
            );
        }
        let record = self.managed_updates[key].clone();
        let unchanged = self
            .managed_release_content(id, force)
            .is_ok_and(|content| content == (record.prior.clone(), record.candidate.clone()));
        if !authorize() {
            return self.finish_managed(
                key,
                id,
                binding,
                Phase::Failed,
                "managed_authority_refused",
            );
        }
        if !unchanged
            || self
                .apply_release_with_force(self.revision, id, ReleaseAction::Install, true, force)
                .is_err()
        {
            let restored = self
                .managed_restart_prior(id, &record.prior, restart, authorize)
                .is_ok();
            let phase = if restored {
                Phase::Restored
            } else {
                self.managed_failure_phase(id)
            };

            return self.finish_managed(key, id, binding, phase, "managed_install_refused");
        }
        self.managed_phase(key, Phase::Installed, "managed_installed")?;
        if restart {
            self.managed_phase(key, Phase::Restarting, "managed_restarting")?;
            if !authorize() {
                return self.finish_managed(
                    key,
                    id,
                    binding,
                    Phase::Failed,
                    "managed_authority_refused",
                );
            }
            if self.start(id).is_err() {
                if self.terminate(id).is_err() || self.managed_custody_released(id).is_err() {
                    return self.finish_managed(
                        key,
                        id,
                        binding,
                        Phase::Uncertain,
                        "managed_uncertain",
                    );
                }
                self.saved.desired.remove(id);
                let restored = self
                    .restore_managed_prior(id, &record.prior, authorize)
                    .and_then(|_| self.managed_restart_prior(id, &record.prior, true, authorize))
                    .is_ok();
                let phase = if restored {
                    Phase::Restored
                } else {
                    self.managed_failure_phase(id)
                };

                return self.finish_managed(key, id, binding, phase, "managed_restored");
            }
        }
        self.finish_managed(key, id, binding, Phase::Succeeded, "managed_succeeded")
    }
    fn refuse_managed_before_stop(&mut self, key: &str, id: &str, binding: &str) -> Result<V> {
        let record = self
            .managed_updates
            .get(key)
            .context("managed intent missing")?
            .clone();
        let same = self
            .live
            .get_mut(id)
            .and_then(|live| live.process.status().ok())
            .is_some_and(|owner| {
                owner.running
                    && owner.pid == record.owner
                    && self.saved.owners.get(id) == Some(&record.owner)
                    && self.saved.launches.get(id) == Some(&record.lifetime)
            });
        let phase = if same {
            self.saved.desired.insert(id.into());
            self.saved.suspended.remove(id);
            Phase::Refused
        } else {
            Phase::Uncertain
        };
        self.managed_updates.get_mut(key).unwrap().phase = phase;
        // This records a confirmed refusal/uncertainty, never a Broker effect.
        let outcome = self
            .inbox_fact("managed_prestop_refused", id, inbox::Fact::UpdateFailed)
            .and_then(|_| self.record_effect_state(id, "update", key, false));
        if outcome.is_err() {
            self.blocked = true;
        }
        outcome?;
        self.managed_update_result(key, id, binding)?
            .context("managed result missing")
    }
    fn managed_custody_released(&self, id: &str) -> Result<()> {
        part(id)?;
        let run = self.base.join("run");
        plain(&run, true)?;
        let service = run.join(id);
        plain(&service, true)?;
        let lock = service.join("custody.lock");
        plain(&lock, false)?;
        let file = fs::OpenOptions::new().read(true).write(true).open(lock)?;
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(error) => return Err(error.into()),
            }
        }
        ensure!(
            file.metadata()?.len() == 0,
            "unconfirmed managed target teardown"
        );
        Ok(())
    }
    fn managed_failure_phase(&mut self, id: &str) -> Phase {
        self.saved.desired.remove(id);
        self.saved.suspended.insert(id.into());
        if self.terminate(id).is_err() || self.managed_custody_released(id).is_err() {
            Phase::Uncertain
        } else {
            Phase::Failed
        }
    }
    fn restore_managed_prior(
        &mut self,
        id: &str,
        prior: &str,
        authorize: &dyn Fn() -> bool,
    ) -> Result<()> {
        ensure!(authorize(), "managed authority changed");
        self.restore_release(self.revision, id)?;
        ensure!(
            self.managed_current_identity(id)? == prior,
            "managed prior receipt changed"
        );
        Ok(())
    }
    fn managed_restart_prior(
        &mut self,
        id: &str,
        prior: &str,
        restart: bool,
        authorize: &dyn Fn() -> bool,
    ) -> Result<()> {
        ensure!(authorize(), "managed authority changed");
        self.broker_effect_allowed()?;
        ensure!(
            self.managed_current_identity(id)? == prior,
            "managed prior receipt changed"
        );
        ensure!(
            !self.live.contains_key(id) && !self.saved.owners.contains_key(id),
            "ambiguous managed prior owner"
        );
        self.managed_custody_released(id)?;
        if restart {
            ensure!(authorize(), "managed authority changed");
            self.start(id)?;
        }
        Ok(())
    }
    fn managed_phase(&mut self, key: &str, phase: Phase, event: &str) -> Result<()> {
        self.managed_updates
            .get_mut(key)
            .context("managed operation missing")?
            .phase = phase;
        self.persist(event, None)
    }
    fn finish_managed(
        &mut self,
        key: &str,
        id: &str,
        binding: &str,
        phase: Phase,
        event: &str,
    ) -> Result<V> {
        // Persist only what the owned operation already observed. Peer or actor
        // loss cannot block settlement and confers no fresh effect authority.
        let success = phase == Phase::Succeeded;
        self.managed_updates
            .get_mut(key)
            .context("managed operation missing")?
            .phase = phase;
        let outcome = (|| -> Result<()> {
            if !success {
                self.inbox_fact(event, id, inbox::Fact::UpdateFailed)?;
            }
            (self.observer)("managed_finalizing");
            self.record_effect_state(id, "update", key, success)
        })();
        if outcome.is_err() {
            self.blocked = true;
        }
        outcome?;
        self.managed_update_result(key, id, binding)?
            .context("managed result missing")
    }
    pub(super) fn recover_managed_updates(&mut self) {
        // A normal StopAll may clear lifecycle suspension flags. The durable
        // unknown operation remains an independent fence against fresh automatic
        // startup; later explicit desired intent can still resume normally.
        if self
            .managed_updates
            .values()
            .any(|record| record.phase == Phase::Uncertain || !record.phase.terminal())
        {
            self.fresh_startup = false;
        }
        // Reconcile existing custody first. Never resume an unclaimed effect
        // from a saved phase or relaunch an owner whose outcome is uncertain.
        for record in self
            .managed_updates
            .values_mut()
            .filter(|r| !r.phase.terminal())
        {
            self.saved.desired.remove(&record.target);
            self.saved.suspended.insert(record.target.clone());
            record.phase = Phase::Uncertain;
        }
    }
}
