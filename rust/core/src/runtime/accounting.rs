//! Only a trusted, enrolled, pristine workspace can establish known-zero history.
use super::*;
use metrics::{Fault, LineCounts, MetricsLedger, Observation, Termination};
pub(super) fn restore(ws: &Workspace, saved: &Saved) -> Result<Option<MetricsLedger>> {
    let Some(epoch) = &saved.metrics_epoch else {
        return Ok(None);
    };
    let mut ledger = MetricsLedger::decode(ws.read(metrics::KEY)?.context("metrics missing")?)?;
    ensure!(ledger.epoch() == epoch, "metrics epoch mismatch");
    ledger.recover();
    Ok(Some(ledger))
}
pub(super) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
pub(super) fn sample(
    s: &lasso_process::Snapshot,
    since: Instant,
    terminal: bool,
) -> Result<Observation> {
    let c = s
        .output
        .as_ref()
        .and_then(|w| w.counts.as_ref())
        .context("missing process counters")?;
    let (o, e) = (&c.stdout, &c.stderr);
    Ok(Observation {
        pid: s.pid,
        elapsed_ms: since.elapsed().as_millis().try_into()?,
        complete: o.complete && e.complete && (!terminal || (o.eof && e.eof)),
        counts: LineCounts {
            stdout_lines: o.lines,
            stderr_lines: e.lines,
            combined_entries: o
                .records
                .checked_add(e.records)
                .context("counter overflow")?,
        },
    })
}
impl Runtime {
    pub fn metrics_pristine(&self) -> bool {
        self.broker_profile
            && self.metrics.is_none()
            && !self.blocked
            && self.workspace.generation().ok() == Some(self.revision)
            && self.broker_pristine()
            && matches!(self.workspace.read(metrics::KEY), Ok(Some(value)) if value == json!({"version":1,"state":"pristine"}))
    }
    pub(super) fn admit_metrics(&mut self) -> Result<()> {
        if self.metrics_pristine() {
            self.broker_effect_allowed()?;
            use sha2::{Digest, Sha256};
            let epoch = format!(
                "{:x}",
                Sha256::digest(format!(
                    "{}:{}:{}",
                    self.inventory.digest,
                    self.revision,
                    chrono::Utc::now().to_rfc3339()
                ))
            );
            let ledger = MetricsLedger::from_pristine(
                &self
                    .workspace
                    .read(metrics::KEY)?
                    .context("missing pristine marker")?,
                &epoch,
                self.inventory.services.keys().cloned(),
            )?;
            self.saved.metrics_epoch = Some(epoch);
            self.metrics = Some(ledger);
        }
        Ok(())
    }
    pub(super) fn attach_metrics(&self, changes: &mut Vec<Change>) -> Result<()> {
        if let Some(m) = &self.metrics {
            changes.push(Change::put(metrics::KEY, m.document()?));
        }
        Ok(())
    }
    pub fn metrics_snapshot(&mut self, id: &str) -> Result<V> {
        ensure!(
            !self.blocked && self.workspace.generation()? == self.revision,
            "metrics custody unavailable"
        );
        let m = self.metrics.as_mut().context("metrics unavailable")?;
        if let Some(r) = self.live.get_mut(id) {
            let s = r.process.status()?;
            ensure!(s.running, "unreconciled exit");
            let obs = sample(&s, r.since, false)?;
            m.observe(id, s.pid, obs.counts, obs.elapsed_ms, obs.complete)?;
            m.projection(id, true, Some(s.pid), Some(obs.elapsed_ms))
        } else {
            m.projection(id, false, None, None)
        }
    }
    pub fn metrics_collection(&mut self) -> Result<V> {
        ensure!(
            self.metrics.is_some()
                && !self.blocked
                && self.workspace.generation()? == self.revision,
            "metrics unavailable"
        );
        let ids: Vec<_> = self.inventory.services.keys().cloned().collect();
        let mut services = Vec::new();
        for id in ids {
            services.push(self.metrics_snapshot(&id)?);
        }
        Ok(json!({"services":services}))
    }
    pub(super) fn finish_process(&mut self, id: &str, kind: Termination) -> Result<()> {
        if let Some(r) = self.live.get_mut(id) {
            let state = match &mut r.process {
                terminal::Process::Ordinary(p) => Some(p.stop_snapshot()?),
                #[cfg(target_os = "linux")]
                terminal::Process::Terminal(_, _) => {
                    r.process.stop()?;
                    None
                }
            };
            if let Some(m) = &mut self.metrics {
                use lasso_process::StopWitness;
                let witnessed = state.as_ref().and_then(|state| match state.stop_witness {
                    Some(StopWitness::Stopped) => Some(Termination::Stopped),
                    Some(StopWitness::Exited) => Some(Termination::Exited),
                    Some(StopWitness::Crashed) => Some(Termination::Crashed),
                    Some(StopWitness::Ambiguous) | None => None,
                });
                match witnessed {
                    Some(observed) if kind == Termination::Stopped || kind == observed => {
                        let result = state
                            .as_ref()
                            .context("terminal output accounting unavailable")
                            .and_then(|state| sample(state, r.since, true))
                            .and_then(|observation| m.finished(id, observed, &now(), observation));
                        if result.is_err() {
                            m.mark_service_unavailable(id, Fault::IncompleteOutput)?;
                        }
                    }
                    _ => m.mark_service_unavailable(id, Fault::AmbiguousTermination)?,
                }
            }
        }
        self.saved.owners.remove(id);
        self.live.remove(id);
        self.retry.remove(id);
        Ok(())
    }
}
