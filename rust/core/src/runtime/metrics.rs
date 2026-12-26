//! Native metrics provenance. A pristine marker contains no initialized counts.
use anyhow::{Result, ensure};
use lasso_state::Workspace;
use serde_json::{Value, json};

pub const KEY: &str = "service-metrics-v1";

/// Evaluated by a trusted NEW-root initializer before its first atomic commit.
/// This function does not mutate state or infer pristine history from key names.
pub fn fresh_metrics_document(workspace: &Workspace) -> Result<Value> {
    let snapshot = workspace.snapshot()?;
    ensure!(
        snapshot.generation == 0 && snapshot.documents.is_empty(),
        "metrics source is not fresh"
    );
    Ok(json!({"version":1,"state":"pristine"}))
}

const MAX_SAFE: u64 = 9_007_199_254_740_991;
const MAX_SERVICES: usize = 256;
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Termination {
    Stopped,
    Exited,
    Crashed,
}
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Interrupted,
    UncertainLaunch,
    IncompleteOutput,
    Capacity,
    CounterOverflow,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LaunchFailure {
    NotStarted,
    Uncertain,
}
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LineCounts {
    pub combined_entries: u64,
    pub stdout_lines: u64,
    pub stderr_lines: u64,
}
pub struct Observation {
    pub pid: u32,
    pub counts: LineCounts,
    pub elapsed_ms: u64,
    pub complete: bool,
}
impl LineCounts {
    fn validate(&self) -> Result<()> {
        ensure!(
            [self.combined_entries, self.stdout_lines, self.stderr_lines]
                .iter()
                .all(|v| *v <= MAX_SAFE)
                && u128::from(self.stdout_lines) + u128::from(self.stderr_lines)
                    <= u128::from(self.combined_entries),
            "metrics source unavailable"
        );
        Ok(())
    }
    fn add(self, other: Self) -> Result<Self> {
        fn add(a: u64, b: u64) -> Result<u64> {
            a.checked_add(b)
                .filter(|n| *n <= MAX_SAFE)
                .ok_or_else(|| anyhow::anyhow!("metrics source unavailable"))
        }
        Ok(Self {
            combined_entries: add(self.combined_entries, other.combined_entries)?,
            stdout_lines: add(self.stdout_lines, other.stdout_lines)?,
            stderr_lines: add(self.stderr_lines, other.stderr_lines)?,
        })
    }
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Current {
    pid: u32,
    launch_id: u64,
    observed_duration_ms: u64,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Row {
    launch_count: u64,
    stop_count: u64,
    exit_count: u64,
    crash_count: u64,
    restart_count: u64,
    total_run_duration_ms: u64,
    last_run_duration_ms: Option<u64>,
    started_at: Option<String>,
    finished_at: Option<String>,
    last_termination: Option<Termination>,
    current: Option<Current>,
    pending_restart: Option<bool>,
    current_logs: LineCounts,
    archived_log_totals: LineCounts,
    completed_log_runs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fault: Option<Fault>,
}
fn bounded_add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .filter(|n| *n <= MAX_SAFE)
        .ok_or_else(|| anyhow::anyhow!("metrics source unavailable"))
}
fn timestamp(value: &str) -> Result<()> {
    ensure!(
        value.len() <= 64 && chrono::DateTime::parse_from_rfc3339(value).is_ok(),
        "metrics source unavailable"
    );
    Ok(())
}
impl Row {
    fn validate(&self) -> Result<()> {
        ensure!(
            [
                self.launch_count,
                self.stop_count,
                self.exit_count,
                self.crash_count,
                self.restart_count,
                self.total_run_duration_ms,
                self.completed_log_runs
            ]
            .iter()
            .all(|n| *n <= MAX_SAFE)
                && self.last_run_duration_ms.is_none_or(|n| n <= MAX_SAFE)
                && self.restart_count <= self.launch_count,
            "metrics source unavailable"
        );
        let ended = u128::from(self.stop_count)
            + u128::from(self.exit_count)
            + u128::from(self.crash_count);
        ensure!(
            ended + u128::from(self.current.is_some()) == u128::from(self.launch_count),
            "metrics source unavailable"
        );
        ensure!(
            self.completed_log_runs == self.launch_count.saturating_sub(1)
                && self
                    .last_run_duration_ms
                    .is_none_or(|n| n <= self.total_run_duration_ms),
            "metrics source unavailable"
        );
        if self.launch_count == 0 {
            ensure!(
                self.started_at.is_none()
                    && self.finished_at.is_none()
                    && self.last_termination.is_none()
                    && self.last_run_duration_ms.is_none()
                    && self.total_run_duration_ms == 0
                    && self.current_logs.combined_entries == 0
                    && self.archived_log_totals.combined_entries == 0,
                "metrics source unavailable"
            );
        } else {
            ensure!(self.started_at.is_some(), "metrics source unavailable");
            if self.current.is_none() {
                ensure!(
                    self.finished_at.is_some()
                        && self.last_termination.is_some()
                        && self.last_run_duration_ms.is_some(),
                    "metrics source unavailable"
                );
            }
        }
        for time in [&self.started_at, &self.finished_at].into_iter().flatten() {
            timestamp(time)?;
        }
        if let Some(current) = &self.current {
            ensure!(
                current.pid > 0
                    && current.launch_id == self.launch_count
                    && current.observed_duration_ms <= MAX_SAFE
                    && self.pending_restart.is_none()
                    && self.started_at.is_some()
                    && self.finished_at.is_none(),
                "metrics source unavailable"
            );
        }
        self.current_logs.validate()?;
        self.archived_log_totals.validate()?;
        Ok(())
    }
}
/// Pure accounting state. Runtime alone supplies observed events and persists
/// it together with lifecycle state; this object does not launch or read a process.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MetricsLedger {
    version: u8,
    state: String,
    epoch: String,
    services: std::collections::BTreeMap<String, Row>,
}
impl MetricsLedger {
    /// Caller must also prove the trusted initial vector and absence of prior
    /// unfenced lifecycle state. A matching marker alone grants no such proof.
    pub fn from_pristine(
        marker: &Value,
        epoch: &str,
        ids: impl IntoIterator<Item = String>,
    ) -> Result<Self> {
        ensure!(
            *marker == json!({"version":1,"state":"pristine"}),
            "metrics source unavailable"
        );
        let mut services = std::collections::BTreeMap::new();
        for id in ids {
            crate::manifest::part(&id)?;
            ensure!(
                services.len() < MAX_SERVICES && services.insert(id, Row::default()).is_none(),
                "metrics source unavailable"
            );
        }
        let ledger = Self {
            version: 1,
            state: "ready".into(),
            epoch: epoch.into(),
            services,
        };
        ledger.validate()?;
        Ok(ledger)
    }
    pub fn decode(value: Value) -> Result<Self> {
        let ledger: Self = serde_json::from_value(value)
            .map_err(|_| anyhow::anyhow!("metrics source unavailable"))?;
        ledger.validate()?;
        Ok(ledger)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1
                && self.state == "ready"
                && self.epoch.len() == 64
                && self
                    .epoch
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && self.services.len() <= MAX_SERVICES,
            "metrics source unavailable"
        );
        for (id, row) in &self.services {
            crate::manifest::part(id)?;
            row.validate()?;
        }
        Ok(())
    }
    pub fn epoch(&self) -> &str {
        &self.epoch
    }
    pub fn document(&self) -> Result<Value> {
        self.validate()?;
        Ok(serde_json::to_value(self)?)
    }
    pub fn mark_service_unavailable(&mut self, id: &str, fault: Fault) -> Result<()> {
        let row = self
            .services
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("metrics source unavailable"))?;
        if row.fault.is_none() {
            row.fault = Some(fault);
        }
        Ok(())
    }
    /// Stopped readers cannot resolve a launch, reopen a PID or erase
    /// unavailable counters by running the normal recovery algorithm.
    pub(super) fn settled(&self, launches: &std::collections::BTreeMap<String, u64>) -> bool {
        if launches.iter().any(|(id, n)| {
            *n == 0
                || self
                    .services
                    .get(id)
                    .is_none_or(|row| row.launch_count != *n)
        }) || self
            .services
            .iter()
            .any(|(id, row)| row.launch_count != launches.get(id).copied().unwrap_or(0))
        {
            return false;
        }
        !self.services.is_empty()
            && self
                .services
                .values()
                .all(|r| r.current.is_none() && r.pending_restart.is_none() && r.fault.is_none())
    }
    pub fn recover(&mut self) {
        for row in self.services.values_mut() {
            if row.fault.is_none() {
                if row.pending_restart.is_some() {
                    row.fault = Some(Fault::UncertainLaunch);
                } else if row.current.is_some() {
                    row.fault = Some(Fault::Interrupted);
                }
            }
        }
    }
    fn row(&self, id: &str) -> Result<Row> {
        let row = self
            .services
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("metrics source unavailable"))?;
        ensure!(row.fault.is_none(), "metrics source unavailable");
        Ok(row.clone())
    }
    /// Only a trusted process outcome can establish that no child started.
    /// Ambiguous failures retain the reservation and make only this service unknown.
    pub fn launch_failed(&mut self, id: &str, classification: LaunchFailure) -> Result<()> {
        let mut row = self.row(id)?;
        ensure!(
            row.pending_restart.is_some() && row.current.is_none(),
            "metrics source unavailable"
        );
        if classification == LaunchFailure::NotStarted {
            row.pending_restart = None;
        } else {
            row.fault = Some(Fault::UncertainLaunch);
        }
        self.services.insert(id.into(), row);
        Ok(())
    }
    pub fn reserve_launch(&mut self, id: &str, restart: bool) -> Result<()> {
        let mut row = self.row(id)?;
        ensure!(
            row.current.is_none() && row.pending_restart.is_none(),
            "metrics source unavailable"
        );
        row.pending_restart = Some(restart);
        self.services.insert(id.into(), row);
        Ok(())
    }
    pub fn launched(&mut self, id: &str, pid: u32, at: &str) -> Result<()> {
        timestamp(at)?;
        ensure!(pid > 0, "metrics source unavailable");
        let mut row = self.row(id)?;
        let restart = row
            .pending_restart
            .take()
            .ok_or_else(|| anyhow::anyhow!("metrics source unavailable"))?;
        ensure!(row.current.is_none(), "metrics source unavailable");
        if row.launch_count > 0 {
            row.archived_log_totals = row.archived_log_totals.add(row.current_logs)?;
            row.completed_log_runs = bounded_add(row.completed_log_runs, 1)?;
        }
        row.launch_count = bounded_add(row.launch_count, 1)?;
        if restart {
            row.restart_count = bounded_add(row.restart_count, 1)?;
        }
        row.current = Some(Current {
            pid,
            launch_id: row.launch_count,
            observed_duration_ms: 0,
        });
        row.current_logs = LineCounts::default();
        row.started_at = Some(at.into());
        row.finished_at = None;
        row.last_termination = None;
        row.validate()?;
        self.services.insert(id.into(), row);
        Ok(())
    }
    fn observed(
        row: &mut Row,
        pid: u32,
        counts: LineCounts,
        elapsed_ms: u64,
        complete: bool,
    ) -> Result<()> {
        ensure!(complete, "metrics source unavailable");
        counts.validate()?;
        let current = row
            .current
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("metrics source unavailable"))?;
        ensure!(
            current.pid == pid
                && elapsed_ms >= current.observed_duration_ms
                && elapsed_ms <= MAX_SAFE
                && counts.combined_entries >= row.current_logs.combined_entries
                && counts.stdout_lines >= row.current_logs.stdout_lines
                && counts.stderr_lines >= row.current_logs.stderr_lines,
            "metrics source unavailable"
        );
        current.observed_duration_ms = elapsed_ms;
        row.current_logs = counts;
        Ok(())
    }
    pub fn observe(
        &mut self,
        id: &str,
        pid: u32,
        counts: LineCounts,
        elapsed_ms: u64,
        complete: bool,
    ) -> Result<()> {
        let mut row = self.row(id)?;
        Self::observed(&mut row, pid, counts, elapsed_ms, complete)?;
        self.services.insert(id.into(), row);
        Ok(())
    }
    pub fn finished(
        &mut self,
        id: &str,
        kind: Termination,
        at: &str,
        observation: Observation,
    ) -> Result<()> {
        let Observation {
            pid,
            counts,
            elapsed_ms,
            complete,
        } = observation;
        timestamp(at)?;
        let mut row = self.row(id)?;
        Self::observed(&mut row, pid, counts, elapsed_ms, complete)?;
        match kind {
            Termination::Stopped => row.stop_count = bounded_add(row.stop_count, 1)?,
            Termination::Exited => row.exit_count = bounded_add(row.exit_count, 1)?,
            Termination::Crashed => row.crash_count = bounded_add(row.crash_count, 1)?,
        }
        row.total_run_duration_ms = bounded_add(row.total_run_duration_ms, elapsed_ms)?;
        row.last_run_duration_ms = Some(elapsed_ms);
        row.finished_at = Some(at.into());
        row.last_termination = Some(kind);
        row.current = None;
        row.validate()?;
        self.services.insert(id.into(), row);
        Ok(())
    }
    pub fn projection(
        &self,
        id: &str,
        running: bool,
        pid: Option<u32>,
        current_duration_ms: Option<u64>,
    ) -> Result<Value> {
        let row = self.row(id)?;
        match &row.current {
            Some(current) => ensure!(
                running
                    && pid == Some(current.pid)
                    && current_duration_ms
                        .is_some_and(|n| n >= current.observed_duration_ms && n <= MAX_SAFE),
                "metrics source unavailable"
            ),
            None => ensure!(
                !running
                    && pid.is_none()
                    && current_duration_ms.is_none()
                    && row.pending_restart.is_none(),
                "metrics source unavailable"
            ),
        }
        Ok(
            json!({"serviceId":id,"process":{"running":running,"pid":pid,"command":null,"provider":null,"providerServiceId":null,"startedAt":row.started_at,"finishedAt":row.finished_at,"currentRunDurationMs":current_duration_ms,"lastRunDurationMs":row.last_run_duration_ms,"totalRunDurationMs":row.total_run_duration_ms,"launchCount":row.launch_count,"stopCount":row.stop_count,"exitCount":row.exit_count,"crashCount":row.crash_count,"restartCount":row.restart_count,"lastTermination":row.last_termination},"logs":{"current":{"logPath":null,"stdoutPath":null,"stderrPath":null,"combinedEntries":row.current_logs.combined_entries,"stdoutLines":row.current_logs.stdout_lines,"stderrLines":row.current_logs.stderr_lines},"archives":{"count":null,"maxArchives":null}},"provenance":{"source":"native-lifetime-v1","epoch":self.epoch,"durationBasis":"observed-monotonic-ownership","archiveSource":"unavailable"}}),
        )
    }
}
