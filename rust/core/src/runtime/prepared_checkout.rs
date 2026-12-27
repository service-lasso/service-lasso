//! Process-only phase for explicit, fully prepared checkout startup.
//! Until the final commit, recovery sees only the previous desired roots.
use super::*;
use crate::baseline::{self, Observation, Step};

impl Runtime {
    fn prepared_roots(&self, setup_blocked: bool) -> Result<Vec<String>> {
        self.validate_current()?;
        let mut roots = Vec::new();
        for entry in baseline::checkout(&self.inventory)? {
            let id = entry.id;
            let m = &self.inventory.services[id];
            let state = Observation {
                installed: m.get("artifact").is_none() || self.saved.installed.contains_key(id),
                configured: self.saved.data_paths.contains_key(id),
                managed: self.running(id),
                artifact_command: self.saved.installed.contains_key(id),
                ..Default::default()
            };
            match entry.next(&state, setup_blocked) {
                Step::Disabled | Step::Unsupported => continue,
                Step::Install | Step::Configure | Step::Setup => bail!("unprepared checkout"),
                Step::Start => roots.push(id.to_owned()),
                Step::Running | Step::AwaitSetup | Step::NoCommand | Step::Provider => (),
            }
            self.verify_run(id, &self.config_for_run(id)?)?;
            if m["role"] == "provider" {
                ensure!(self.dependency_ready(id), "unavailable provider");
            }
        }
        let mut earlier = BTreeSet::new();
        for id in &roots {
            for dep in self.inventory.order(id)? {
                ensure!(
                    !self.saved.suspended.contains(&dep),
                    "suspended checkout dependency"
                );
                if dep != *id {
                    ensure!(
                        earlier.contains(&dep) || self.dependency_ready(&dep),
                        "unprepared dependency"
                    );
                }
            }
            validate_service_policy(&self.inventory.services[id])?;
            self.command(id)?;
            earlier.insert(id.clone());
        }
        Ok(roots)
    }

    fn checkout_ready(&mut self, id: &str) -> Result<()> {
        let owner = self
            .live
            .get_mut(id)
            .context("checkout owner unavailable")?;
        ensure!(
            owner.process.status()?.running
                && owner.config.healthy()
                && owner.process.status()?.running,
            "checkout owner not ready"
        );
        Ok(())
    }

    fn verify_checkout_owner(&mut self, id: &str) -> Result<()> {
        if self.inventory.services[id]["role"] == "provider" {
            ensure!(self.dependency_ready(id), "provider changed");
        } else {
            self.checkout_ready(id)?;
            self.verify_run(id, &self.config_for_run(id)?)?;
        }
        Ok(())
    }

    /// Called in the supervisor admission callback, before normal recovery.
    /// A previously interrupted launch belongs to ordinary recovery alone.
    pub fn admit_prepared_checkout(&self) -> Result<()> {
        ensure!(
            self.saved.desired.is_empty()
                && self.saved.owners.is_empty()
                && self.saved.pending.is_none()
                && !self.autostart_enabled()?,
            "prepared checkout requires settled recovery"
        );
        self.prepared_roots(false)
            .context("prepared checkout inputs unavailable")?;
        Ok(())
    }

    /// Trusted actor entry only. No public request or durable policy change.
    pub fn start_prepared_checkout(
        &mut self,
        expected: u64,
        setup_blocked: bool,
    ) -> Result<Vec<String>> {
        ensure!(
            !self.blocked
                && !self.restart_doctor_busy()
                && expected == self.revision
                && self.retry.is_empty()
                && !self.autostart_enabled()?,
            "checkout admission refused"
        );
        self.broker_effect_allowed()?;
        self.audit_ready()?;
        let roots = self.prepared_roots(setup_blocked)?;
        if roots.is_empty() {
            return Ok(roots);
        }
        let mut attempted = Vec::new();
        let result = (|| -> Result<()> {
            for id in &roots {
                self.validate_current()?;
                for dep in self.inventory.order(id)? {
                    if dep != *id {
                        self.verify_checkout_owner(&dep)?;
                    }
                }
                ensure!(!self.running(id), "checkout already running");
                attempted.push(id);
                self.broker_effect_allowed()?;
                self.try_launch(id, false, true)?;
                (self.observer)("checkout_owner_ready");
            }
            self.validate_current()?;
            let mut checked = BTreeSet::new();
            for id in &roots {
                for dep in self.inventory.order(id)? {
                    if checked.insert(dep.clone()) {
                        self.verify_checkout_owner(&dep)?;
                    }
                }
            }
            self.validate_current()?;
            self.broker_effect_allowed()?;
            (self.observer)("checkout_commit_ready");
            Ok(())
        })();
        if let Err(error) = result {
            for id in attempted.into_iter().rev() {
                if let Err(cleanup) = self.terminate(id) {
                    self.blocked = true;
                    return Err(cleanup.context("checkout cleanup uncertain"));
                }
            }
            if !self.blocked {
                self.persist("rolled_back", None)?;
            }
            return Err(error);
        }
        self.saved.desired.extend(roots.iter().cloned());
        self.persist("generation_committed", None)?;
        Ok(roots)
    }
}
