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
#[derive(Default)]
pub(super) struct Journal {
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
        let rows: BTreeMap<String, Run> = serde_json::from_value(value)?;
        ensure!((1..=MAX_RUNS).contains(&rows.len()), "invalid journal size");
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
            live: BTreeMap::new(),
        })
    }
}
impl Runtime {
    pub(super) fn command_occupies_service(&self, id: &str) -> bool {
        self.commands
            .rows
            .values()
            .any(|r| r.service == id && matches!(r.outcome, Outcome::Claimed | Outcome::Uncertain))
    }
    fn save_commands(&mut self) -> Result<()> {
        ensure!(!self.blocked, "reopen required");
        let doc = serde_json::to_value(&self.commands.rows)?;
        let mut saved = self.saved.clone();
        saved.actions_epoch = Some(digest(&doc)?);
        let state = serde_json::to_value(&saved)?;
        let mut next = self.workspace.snapshot()?;
        ensure!(self.revision == next.generation, "command revision changed");
        next.generation = u64::MAX;
        next.documents.insert(KEY.into(), state.clone());
        next.documents.insert(JOURNAL.into(), doc.clone());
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
        let commit = self.workspace.commit(
            self.revision,
            vec![Change::put(KEY, state), Change::put(JOURNAL, doc)],
        );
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
    pub fn commands_active(&self) -> bool {
        !self.commands.live.is_empty()
    }
    pub fn commands_pending(&self) -> bool {
        self.commands.reserved() != 0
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
                    if row.reload_owner == Some((0, 0)) && out.completion() == Completion::Exited {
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
    pub fn stop_commands(&mut self) -> Result<()> {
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
    pub fn claim_command(
        &mut self,
        owner: &str,
        key: &str,
        service: &str,
        action: &str,
        input: CommandInput<'_>,
    ) -> Result<()> {
        ensure!(
            valid_hash(owner) && valid_hash(key),
            "invalid command identity"
        );
        self.broker_effect_allowed()?;
        let binding = self.command_action_binding(service, action, input)?;
        if let Some(row) = self.commands.rows.get(key) {
            ensure!(
                row.owner == owner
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
            return Err(e);
        }
        let mut launch = || -> Result<OwnedTask> {
            let cfg = self.config_for_run(service)?;
            self.materialize(service, &cfg)?;
            let (current, spec, timeout) = self.prepare_command(service, action, input)?;
            ensure!(current == binding, "command changed");
            if input.origin == CommandOrigin::Reload {
                self.reload_owner(service)?;
            }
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

/// Validate the committed command journal without recovery or authorization.
pub fn inspect_settled(snapshot: &lasso_state::Snapshot) -> Result<()> {
    let saved: Saved = snapshot
        .documents
        .get(KEY)
        .cloned()
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default();
    let journal = Journal::decode(snapshot.documents.get(JOURNAL).cloned(), &saved)?;
    ensure!(journal.reserved() == 0, "unsettled command");
    Ok(())
}
