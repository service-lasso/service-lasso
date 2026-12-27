//! Runtime-wide operations use the same custody and dependency graph as single starts.
use super::*;
const STARTUP: &str = "runtime-startup-v1";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuntimeAction {
    StartAll,
    StopAll,
    Reload,
    SetAutostart(bool),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Startup {
    enabled: bool,
    digest: String,
}

impl Runtime {
    /// Read the effective opt-in without consuming the one-shot startup decision.
    pub fn observed_autostart(&self) -> Result<bool> {
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "startup custody unavailable"
        );
        self.validate_current()?;
        self.autostart_enabled()
    }
    pub fn autostart_enabled(&self) -> Result<bool> {
        let Some(raw) = self.workspace.read(STARTUP)? else {
            return Ok(false);
        };
        let setting: Startup = serde_json::from_value(raw)?;
        Ok(setting.enabled && setting.digest == self.inventory.digest)
    }

    // Called once by the gateway after worker admission, never by a read-only
    // utility, candidate verification, or policy worker reconnection.
    pub fn apply_startup(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.fresh_startup) || !self.autostart_enabled()? {
            return Ok(());
        }
        self.validate_current()?;
        let roots: Vec<_> = self
            .order
            .iter()
            .filter(|id| {
                let m = &self.inventory.services[*id];
                m["enabled"] != false && m["role"] != "provider" && m["autostart"] == true
            })
            .cloned()
            .collect();
        self.start_roots(&roots)
    }

    fn validate_roots(&self, roots: &[String]) -> Result<()> {
        let mut checked = BTreeSet::new();
        for id in roots {
            for key in self.inventory.order(id)? {
                if checked.insert(key.clone()) {
                    let m = &self.inventory.services[&key];
                    validate_service_policy(m)?;
                    self.config_for_run(&key)?;
                    if m["role"] == "provider" {
                        ensure!(self.dependency_ready(&key), "provider unavailable");
                    }
                    ensure!(
                        m.get("artifact").is_none() || self.saved.installed.contains_key(&key),
                        "installation required"
                    );
                }
            }
        }
        self.broker_preflight(&checked.into_iter().collect::<Vec<_>>())
    }

    fn start_roots(&mut self, roots: &[String]) -> Result<()> {
        self.validate_roots(roots)?;
        let desired = self.saved.desired.clone();
        let suspended = self.saved.suspended.clone();
        let prior: BTreeSet<_> = self.live.keys().cloned().collect();
        for id in roots {
            if let Err(error) = self.start(id) {
                if !self.blocked {
                    self.saved.desired = desired;
                    self.saved.suspended = suspended;
                    for key in self.order.clone().into_iter().rev() {
                        if !prior.contains(&key) && self.running(&key) {
                            self.terminate(&key)?;
                        }
                    }
                    self.persist("rolled_back", None)?;
                }
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn runtime_targets(&self, action: RuntimeAction) -> Result<Vec<String>> {
        ensure!(
            !self.blocked && self.retry.is_empty(),
            "runtime unavailable"
        );
        self.validate_current()?;
        let mut targets: Vec<_> = self
            .order
            .iter()
            .filter(|id| match action {
                RuntimeAction::StartAll => {
                    self.inventory.services[*id]["enabled"] != false
                        && self.inventory.services[*id]["role"] != "provider"
                        && !self.running(id)
                }
                RuntimeAction::StopAll => self.running(id) || self.saved.desired.contains(*id),
                RuntimeAction::Reload => self.running(id),
                RuntimeAction::SetAutostart(_) => false,
            })
            .cloned()
            .collect();
        match action {
            RuntimeAction::StartAll => self.validate_roots(&targets)?,
            RuntimeAction::StopAll => targets.reverse(),
            RuntimeAction::Reload => {
                self.validate_roots(&targets)?;
                for id in &targets {
                    ensure!(
                        self.inventory
                            .order(id)?
                            .iter()
                            .all(|key| self.dependency_ready(key)),
                        "missing reload dependency"
                    );
                }
            }
            RuntimeAction::SetAutostart(_) => (),
        }
        Ok(targets)
    }

    pub fn apply_runtime(
        &mut self,
        revision: u64,
        action: RuntimeAction,
        approved: &[String],
    ) -> Result<()> {
        ensure!(!self.restart_doctor_busy(), "restart operation busy");
        self.broker_runtime_effect_allowed(action)?;
        ensure!(
            revision == self.revision && self.runtime_targets(action)? == approved,
            "stale runtime confirmation"
        );
        match action {
            RuntimeAction::StartAll => self.start_roots(approved),
            RuntimeAction::StopAll => {
                if !approved.is_empty() {
                    self.saved.suspended.clear();
                    self.shutdown()?;
                }
                Ok(())
            }
            RuntimeAction::Reload => {
                if approved.is_empty() {
                    return Ok(());
                }
                self.persist("reloading", None)?;
                for id in approved.iter().rev() {
                    self.terminate(id)?;
                }
                // Desired roots remain unchanged, including across an interruption.
                for id in approved {
                    self.launch(id, true)?;
                }
                self.persist("generation_committed", None)
            }
            RuntimeAction::SetAutostart(enabled) => {
                let setting = serde_json::to_value(Startup {
                    enabled,
                    digest: self.inventory.digest.clone(),
                })?;
                let result = self
                    .workspace
                    .commit(revision, vec![Change::put(STARTUP, setting)]);
                if result.is_err() {
                    self.blocked = true;
                }
                self.revision = result?;
                Ok(())
            }
        }
    }
}
