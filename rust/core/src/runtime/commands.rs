//! Native command journal. The active controller and private streams never serialize.
use super::*;
use lasso_process::task::{Completion, OwnedTask, TaskState};
use sha2::{Digest, Sha256};

const JOURNAL: &str = "command-runs-v1";
const MAX_RUNS: usize = 128;
const MAX_ACTIVE: usize = 4;
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Claimed,
    Exited,
    TimedOut,
    Cancelled,
    Uncertain,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    // Live witness only. All incomplete claims reopen as uncertain.
    #[serde(skip)]
    reload_owner: Option<(u32, u64)>,
    pub service: String,
    pub action: String,
    owner: String,
    binding: String,
    pub outcome: Outcome,
    pub exit_code: Option<i32>,
    pub started: Option<u64>,
    pub finished: Option<u64>,
    pub elapsed: Option<u64>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    pub epoch: Option<String>,
    pub claims: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub floors: BTreeMap<String, String>,
    #[serde(skip)]
    pub evidence: BTreeMap<String, Vec<String>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionTwo {
    version: u8,
    rows: BTreeMap<String, Run>,
    coverage: Coverage,
}
#[derive(Default)]
pub(super) struct Journal {
    coverage: Coverage,
    rows: BTreeMap<String, Run>,
    live: BTreeMap<String, OwnedTask>,
}
fn digest(value: &V) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}
fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
impl Journal {
    fn reserved(&self) -> usize {
        self.rows
            .values()
            .filter(|row| matches!(row.outcome, Outcome::Claimed | Outcome::Uncertain))
            .count()
    }
    pub(super) fn open(ws: &Workspace, saved: &Saved) -> Result<Self> {
        Self::decode(ws.read(JOURNAL)?, saved)
    }
    fn decode(document: Option<V>, saved: &Saved) -> Result<Self> {
        let (value, seal) = match (document, &saved.actions_epoch) {
            (None, None) => return Ok(Self::default()),
            (Some(value), Some(seal)) => (value, seal),
            _ => bail!("incomplete command journal"),
        };
        ensure!(digest(&value)? == *seal, "command journal changed");
        let (rows, coverage): (BTreeMap<String, Run>, Coverage) = if value.get("version").is_some()
        {
            let doc: VersionTwo = serde_json::from_value(value)?;
            ensure!(
                doc.version == if doc.coverage.floors.is_empty() { 2 } else { 3 }
                    && doc.coverage.floors.len() <= 1024
                    && doc
                        .coverage
                        .floors
                        .iter()
                        .all(|(k, v)| valid_hash(k) && valid_hash(v))
                    && doc.coverage.epoch.as_deref().is_some_and(valid_hash)
                    && doc.coverage.claims.iter().all(|k| doc.rows.contains_key(k)),
                "invalid command coverage"
            );
            (doc.rows, doc.coverage)
        } else {
            (serde_json::from_value(value)?, Coverage::default())
        };
        ensure!(
            (!rows.is_empty() || coverage.epoch.is_some()) && rows.len() <= MAX_RUNS,
            "invalid journal size"
        );
        for (id, row) in &rows {
            part(&row.service)?;
            part(&row.action)?;
            ensure!(
                valid_hash(id) && valid_hash(&row.owner) && valid_hash(&row.binding),
                "invalid command binding"
            );
            let terminal = !matches!(row.outcome, Outcome::Claimed | Outcome::Uncertain);
            ensure!(
                terminal == row.elapsed.is_some()
                    && terminal == row.started.is_some()
                    && terminal == row.finished.is_some()
                    && (row.outcome == Outcome::Exited || row.exit_code.is_none()),
                "invalid command timing"
            );
        }
        Ok(Self {
            rows,
            coverage,
            live: BTreeMap::new(),
        })
    }
}
impl Runtime {
    fn save_commands(&mut self) -> Result<()> {
        ensure!(!self.blocked, "reopen required");
        let doc = if self.commands.coverage.epoch.is_some() {
            serde_json::to_value(VersionTwo {
                version: if self.commands.coverage.floors.is_empty() {
                    2
                } else {
                    3
                },
                rows: self.commands.rows.clone(),
                coverage: self.commands.coverage.clone(),
            })?
        } else {
            serde_json::to_value(&self.commands.rows)?
        };
        let mut saved = self.saved.clone();
        saved.actions_epoch = Some(digest(&doc)?);
        let state = serde_json::to_value(&saved)?;
        let mut next = self.workspace.snapshot()?;
        ensure!(self.revision == next.generation, "command revision changed");
        next.generation = u64::MAX;
        next.documents.insert(KEY.into(), state.clone());
        next.documents.insert(JOURNAL.into(), doc.clone());
        if let Some(m) = &self.metrics {
            next.documents.insert(metrics::KEY.into(), m.document()?);
        }
        let reserve = self
            .commands
            .rows
            .values()
            .filter(|r| r.outcome == Outcome::Claimed)
            .count()
            * 256;
        ensure!(
            next.documents.len() <= 128
                && serde_json::to_vec(&next)?.len() + reserve <= lasso_state::MAX_NATIVE_BYTES,
            "no command capacity"
        );
        let mut changes = vec![Change::put(KEY, state), Change::put(JOURNAL, doc)];
        self.attach_metrics(&mut changes)?;
        let commit = self.workspace.commit(self.revision, changes);
        if commit.is_err() {
            self.blocked = true;
        }
        self.revision = commit?;
        self.saved = saved;
        Ok(())
    }
    pub(super) fn recover_commands(&mut self) -> Result<()> {
        let mut changed = false;
        for row in self.commands.rows.values_mut() {
            if row.outcome == Outcome::Claimed {
                row.outcome = Outcome::Uncertain;
                changed = true;
            }
        }
        if changed {
            self.save_commands()?;
        }
        Ok(())
    }
    pub fn command_run(&self, owner: &str, key: &str) -> Option<&Run> {
        self.commands
            .rows
            .get(key)
            .filter(|row| !self.blocked && row.owner == owner)
    }
    pub fn cancel_command(&self, owner: &str, key: &str) -> Result<()> {
        ensure!(self.command_run(owner, key).is_some(), "unknown command");
        self.commands
            .live
            .get(key)
            .context("command not active")?
            .request_cancel();
        Ok(())
    }
    pub fn command_occupies_service(&self, id: &str) -> bool {
        self.commands
            .rows
            .values()
            .any(|r| r.service == id && matches!(r.outcome, Outcome::Claimed | Outcome::Uncertain))
    }
    pub fn poll_commands(&mut self) -> Result<()> {
        let mut done = Vec::new();
        for (key, task) in &mut self.commands.live {
            let row = self
                .commands
                .rows
                .get_mut(key)
                .context("missing command claim")?;
            let lost = row.reload_owner.is_some_and(|(pid, launch)| {
                self.saved.launches.get(&row.service) != Some(&launch)
                    || self.saved.owners.get(&row.service) != Some(&pid)
                    || !self.live.get_mut(&row.service).is_some_and(|r| {
                        r.process.status().is_ok_and(|s| s.running && s.pid == pid)
                    })
            });
            if lost {
                row.reload_owner = Some((0, 0));
                task.request_cancel();
            }
            match task.poll() {
                Ok(TaskState::Running) => continue,
                Ok(TaskState::Terminal(out)) => {
                    if lost && out.completion() == Completion::Exited {
                        row.outcome = Outcome::Uncertain;
                        done.push(key.clone());
                        continue;
                    }
                    let timing = out.timing();
                    if let (Some(start), Some(end)) = (timing.began_at_ms, timing.finished_at_ms) {
                        row.started = Some(start);
                        row.finished = Some(end);
                        row.elapsed = Some(timing.elapsed_ms);
                        row.exit_code = out.exit_code();
                        row.outcome = match out.completion() {
                            Completion::Exited => Outcome::Exited,
                            Completion::TimedOut => Outcome::TimedOut,
                            Completion::Cancelled => Outcome::Cancelled,
                        };
                    } else {
                        row.outcome = Outcome::Uncertain;
                    }
                }
                Err(_) => row.outcome = Outcome::Uncertain,
            }
            done.push(key.clone());
        }
        if !done.is_empty() {
            for key in done {
                self.commands.live.remove(&key);
            }
            if let Err(e) = self.save_commands() {
                self.blocked = true;
                return Err(e);
            }
        }
        Ok(())
    }
    pub(super) fn stop_commands(&mut self) -> Result<()> {
        for task in self.commands.live.values() {
            task.request_cancel();
        }
        let deadline = Instant::now() + Duration::from_secs(12);
        while !self.commands.live.is_empty() {
            ensure!(Instant::now() < deadline, "command cleanup pending");
            self.poll_commands()?;
            thread::sleep(Duration::from_millis(10));
        }
        ensure!(self.commands.reserved() == 0, "command cleanup uncertain");
        Ok(())
    }
    pub fn verify_coverage(&self, ledger: &Coverage) -> Result<()> {
        self.commands.verify_coverage(ledger)
    }
    /// Advance a family boundary and forget only its verified generated
    /// successes in the same sealed command commit. An interrupted workflow
    /// save may present that exact successful prefix again.
    pub fn retire_workflow(
        &mut self,
        family: &str,
        previous: Option<&str>,
        next: &str,
        keys: &BTreeSet<String>,
    ) -> Result<()> {
        ensure!(
            !self.blocked
                && valid_hash(family)
                && valid_hash(next)
                && self.commands.coverage.epoch.is_some(),
            "invalid retirement"
        );
        let current = self
            .commands
            .coverage
            .floors
            .get(family)
            .map(String::as_str);
        if current == Some(next) {
            ensure!(
                keys.iter().all(|k| !self.commands.rows.contains_key(k)),
                "partial retirement"
            );
            return Ok(());
        }
        ensure!(
            current == previous
                && (current.is_some() || self.commands.coverage.floors.len() < 1024),
            "changed retirement"
        );
        for k in keys {
            ensure!(
                self.commands.coverage.claims.contains(k)
                    && !self.commands.live.contains_key(k)
                    && self.commands.rows.get(k).is_some_and(
                        |row| row.outcome == Outcome::Exited && row.exit_code == Some(0)
                    ),
                "unverified terminal"
            );
        }
        for k in keys {
            self.commands.coverage.claims.remove(k);
            self.commands.rows.remove(k);
        }
        self.commands
            .coverage
            .floors
            .insert(family.to_owned(), next.to_owned());
        if let Err(err) = self.save_commands() {
            self.blocked = true;
            return Err(err);
        }
        Ok(())
    }
    pub fn anchor_workflows(&mut self, epoch: &str) -> Result<()> {
        ensure!(valid_hash(epoch), "invalid workflow epoch");
        if let Some(current) = &self.commands.coverage.epoch {
            ensure!(current == epoch, "workflow epoch mismatch");
            return Ok(());
        }
        self.broker_effect_allowed()?;
        self.admit_metrics()?;
        self.commands.coverage.epoch = Some(epoch.into());
        if let Err(e) = self.save_commands() {
            self.blocked = true;
            return Err(e);
        }
        Ok(())
    }
    pub fn claim_command(
        &mut self,
        owner: &str,
        key: &str,
        service: &str,
        action: &str,
        input: CommandInput<'_>,
    ) -> Result<()> {
        self.claim_inner(owner, key, service, action, input, None, None)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn claim_verified_command(
        &mut self,
        owner: &str,
        key: &str,
        service: &str,
        action: &str,
        input: CommandInput<'_>,
        expected: Option<&str>,
    ) -> Result<()> {
        self.claim_inner(owner, key, service, action, input, None, expected)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn claim_workflow(
        &mut self,
        epoch: &str,
        expected: Option<&str>,
        owner: &str,
        key: &str,
        service: &str,
        action: &str,
        input: CommandInput<'_>,
    ) -> Result<()> {
        ensure!(
            self.commands.coverage.epoch.as_deref() == Some(epoch),
            "workflow epoch mismatch"
        );
        self.claim_inner(
            owner,
            key,
            service,
            action,
            input,
            Some((epoch, expected)),
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn claim_inner(
        &mut self,
        owner: &str,
        key: &str,
        service: &str,
        action: &str,
        input: CommandInput<'_>,
        epoch: Option<(&str, Option<&str>)>,
        approval: Option<&str>,
    ) -> Result<()> {
        ensure!(
            valid_hash(owner) && valid_hash(key),
            "invalid command identity"
        );
        let binding = self.command_action_binding(service, action, input)?;
        ensure!(
            approval.is_none_or(|pin| pin == binding),
            "command approval changed"
        );
        if let Some((_, expected)) = epoch {
            ensure!(
                matches!(input.origin, CommandOrigin::DeclaredSchedule { .. })
                    == expected.is_some()
                    && (input.reference_id.is_none() || expected.is_some())
                    && expected.is_none_or(|pin| pin == binding),
                "scheduled command input changed"
            );
        }
        if let Some(row) = self.commands.rows.get(key) {
            ensure!(
                epoch.is_none()
                    && !self.commands.coverage.claims.contains(key)
                    && row.owner == owner
                    && row.binding == binding
                    && row.service == service
                    && row.action == action,
                "command replay conflict"
            );
            return Ok(());
        }
        ensure!(
            self.commands.reserved() < MAX_ACTIVE
                && self.commands.rows.len() < MAX_RUNS
                && !self.commands.rows.values().any(|r| r.service == service
                    && matches!(r.outcome, Outcome::Claimed | Outcome::Uncertain)),
            "command capacity or custody unavailable"
        );
        self.broker_effect_allowed()?;
        self.admit_metrics()?;
        if epoch.is_some() {
            self.commands.coverage.claims.insert(key.into());
        }
        self.commands.rows.insert(
            key.into(),
            Run {
                owner: owner.into(),
                reload_owner: if input.origin == CommandOrigin::Reload {
                    Some(self.reload_identity(service)?)
                } else {
                    None
                },
                service: service.into(),
                action: action.into(),
                binding: binding.clone(),
                outcome: Outcome::Claimed,
                exit_code: None,
                started: None,
                finished: None,
                elapsed: None,
            },
        );
        if let Err(e) = self.save_commands() {
            self.commands.rows.remove(key);
            self.commands.coverage.claims.remove(key);
            return Err(e);
        }
        let mut launch = || -> Result<OwnedTask> {
            let cfg = self.config_for_run(service)?;
            self.broker_effect_allowed()?;
            self.materialize(service, &cfg)?;
            let (current, spec, timeout) = self.prepare_command(service, action, input)?;
            ensure!(current == binding, "command changed");
            if input.origin == CommandOrigin::Reload {
                self.reload_owner(service)?;
            }
            self.broker_effect_allowed()?;
            Ok(OwnedTask::start(&self.custodian, spec, timeout)?)
        };
        match launch() {
            Ok(task) => {
                self.commands.live.insert(key.into(), task);
            }
            Err(_) => {
                self.commands.rows.get_mut(key).unwrap().outcome = Outcome::Uncertain;
                if let Err(e) = self.save_commands() {
                    self.blocked = true;
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}

impl Journal {
    fn verify_coverage(&self, ledger: &Coverage) -> Result<()> {
        ensure!(
            self.coverage.epoch == ledger.epoch
                && self.coverage.claims.is_subset(&ledger.claims)
                && self.coverage.floors.iter().all(|(k, v)| ledger
                    .evidence
                    .get(k)
                    .is_some_and(|proof| proof.contains(v)))
                && ledger
                    .evidence
                    .iter()
                    .all(|(k, v)| v.first() == Some(k) || self.coverage.floors.contains_key(k)),
            "workflow coverage mismatch"
        );
        Ok(())
    }
}
/// Both leases are held by the offline gateway. Decode without recovering
/// or adopting an ambiguous command, using the boot reader and seal.
pub fn inspect_settled(snapshot: &lasso_state::Snapshot, ledger: &Coverage) -> Result<()> {
    let saved: Saved = snapshot
        .documents
        .get(KEY)
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let commands = Journal::decode(snapshot.documents.get(JOURNAL).cloned(), &saved)?;
    ensure!(commands.reserved() == 0, "unsettled command");
    commands.verify_coverage(ledger)
}
