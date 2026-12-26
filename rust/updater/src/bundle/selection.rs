//! Durable archive references only. No runtime readiness or workspace permission.
use super::*;
use lasso_state::ArtifactProfile;
use std::{
    io::Read,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
pub(super) const KEY: &str = "core-bundle-selection-v1";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionPhase {
    Prepared,
    Reserved,
    TrialFinished,
    Committed,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pending {
    candidate: Envelope,
    profile: ArtifactProfile,
    rollback: bool,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum LastTrial {
    Accepted,
    Rejected,
    SpawnFailed,
}
#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct State {
    schema_version: u8,
    current: Option<Envelope>,
    prior: Option<Envelope>,
    pending: Option<Pending>,
    last_trial: Option<LastTrial>,
}
/// Verified reference metadata; deliberately no executable/selection grant token.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Selected {
    pub current: Option<Release>,
    pub prior: Option<Release>,
    pub pending: bool,
    pub last_trial: Option<String>,
}
enum Trial {
    Accepted,
    Rejected,
    SpawnFailed,
    Uncertain,
}
fn trial(prepared: &mut Materialization, version: &str) -> Result<Trial> {
    prepared.check()?;
    let executable = prepared
        .directory()
        .join(format!("service-lasso{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(executable);
    command
        .arg("--version")
        .env_clear()
        .env("PATH", "")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for key in ["SystemRoot", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return Ok(Trial::SpawnFailed),
    };
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("trial output unavailable"))?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(1025).read_to_end(&mut bytes);
        let _ = tx.send(result.map(|_| bytes));
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let stop = Instant::now() + Duration::from_secs(5);
            loop {
                if child.try_wait()?.is_some() {
                    break;
                }
                if Instant::now() >= stop {
                    thread::spawn(move || {
                        let _ = child.wait();
                    });
                    return Ok(Trial::Uncertain);
                }
                thread::sleep(Duration::from_millis(10));
            }
            break None;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let Some(status) = status else {
        return Ok(Trial::Rejected);
    };
    let bytes = match rx.recv_timeout(Duration::from_secs(1)) {
        Ok(Ok(bytes)) => bytes,
        _ => return Ok(Trial::Uncertain),
    };
    prepared.check()?;
    Ok(
        if status.success() && bytes.len() <= 1024 && bytes == format!("{version}\n").as_bytes() {
            Trial::Accepted
        } else {
            Trial::Rejected
        },
    )
}
impl Store {
    fn selection_state(&self) -> Result<State> {
        let Some(value) = self.document(KEY)? else {
            return Ok(State {
                schema_version: 1,
                ..State::default()
            });
        };
        let state: State = serde_json::from_value(value)?;
        ensure!(
            state.schema_version == 1
                && (state.current.is_some()
                    || state.pending.is_some()
                    || state.last_trial.is_some()),
            "invalid selection journal"
        );
        ensure!(
            state.current.is_some() || state.prior.is_none(),
            "orphan prior selection"
        );
        ensure!(
            state.pending.is_none() || state.last_trial.is_none(),
            "ambiguous pending trial state"
        );
        ensure!(
            state.current.is_some() || !matches!(state.last_trial, Some(LastTrial::Accepted)),
            "accepted selection missing current"
        );
        ensure!(
            state.prior.as_ref().is_none_or(|p| state
                .current
                .as_ref()
                .is_some_and(|c| c.payload != p.payload)),
            "duplicate current and prior selection"
        );
        for envelope in [&state.current, &state.prior].into_iter().flatten() {
            let verified = verify(&self.trust, envelope, false)?;
            let (retained, contents) = self.retained_archive(&verified.release().sha256)?;
            ensure!(
                retained.envelope().payload == envelope.payload && contents.runtime_qualified(),
                "selected archive changed"
            );
        }
        if let Some(pending) = &state.pending {
            let verified = verify(&self.trust, &pending.candidate, false)?;
            self.check_prepared_profile(&pending.candidate, &pending.profile)?;
            ensure!(
                !pending.rollback
                    || state
                        .prior
                        .as_ref()
                        .is_some_and(|e| e.payload == pending.candidate.payload),
                "pending rollback does not match recorded prior"
            );
            ensure!(
                verified.release().sequence <= self.highest_sequence()?
                    && pending.profile.release_fingerprint()
                        == crate::digest(pending.candidate.payload.as_bytes()),
                "pending selection binding changed"
            );
        }
        Ok(state)
    }
    pub fn selected(&self) -> Result<Selected> {
        let state = self.selection_state()?;
        Ok(Selected {
            current: state
                .current
                .as_ref()
                .map(|e| verify(&self.trust, e, false).map(|v| v.release().clone()))
                .transpose()?,
            prior: state
                .prior
                .as_ref()
                .map(|e| verify(&self.trust, e, false).map(|v| v.release().clone()))
                .transpose()?,
            pending: state.pending.is_some(),
            last_trial: state.last_trial.map(|value| {
                match value {
                    LastTrial::Accepted => "accepted",
                    LastTrial::Rejected => "rejected",
                    LastTrial::SpawnFailed => "spawn_failed",
                }
                .into()
            }),
        })
    }
    pub fn materialize_selected(&mut self) -> Result<Materialization> {
        let selected = self.selected()?;
        ensure!(!selected.pending, "uncertain selection retained");
        self.materialize_retained(
            &selected
                .current
                .ok_or_else(|| anyhow::anyhow!("no bundle selected"))?
                .sha256,
        )
    }
    pub fn select(&mut self, sha: &str, manual: bool) -> Result<Selected> {
        self.select_observed(sha, manual, |_| {})
    }
    pub fn select_observed(
        &mut self,
        sha: &str,
        manual: bool,
        observed: impl FnMut(SelectionPhase),
    ) -> Result<Selected> {
        self.select_inner(Some(sha), manual, observed)
    }
    pub fn rollback(&mut self, manual: bool) -> Result<Selected> {
        self.rollback_observed(manual, |_| {})
    }
    pub fn rollback_observed(
        &mut self,
        manual: bool,
        observed: impl FnMut(SelectionPhase),
    ) -> Result<Selected> {
        self.select_inner(None, manual, observed)
    }
    fn select_inner(
        &mut self,
        sha: Option<&str>,
        manual: bool,
        mut observed: impl FnMut(SelectionPhase),
    ) -> Result<Selected> {
        let mut state = self.selection_state()?;
        ensure!(state.pending.is_none(), "uncertain selection retained");
        let rollback = sha.is_none();
        let sha = sha
            .map(str::to_owned)
            .or_else(|| {
                state.prior.as_ref().and_then(|e| {
                    verify(&self.trust, e, false)
                        .ok()
                        .map(|v| v.release().sha256.clone())
                })
            })
            .ok_or_else(|| anyhow::anyhow!("no verified prior selection"))?;
        let (candidate, _) = self.retained_archive(&sha)?;
        if state
            .current
            .as_ref()
            .is_some_and(|e| e.payload == candidate.envelope().payload)
        {
            return self.selected();
        }
        let allowed = if rollback {
            self.rollback_policy(&candidate, manual)?
        } else {
            self.permits_activation(&candidate, manual)?
        };
        ensure!(allowed, "bundle policy defers selection");
        let mut prepared = self.materialize_retained(&sha)?;
        observed(SelectionPhase::Prepared);
        state.pending = Some(Pending {
            candidate: candidate.envelope().clone(),
            profile: prepared.profile().clone(),
            rollback,
        });
        state.last_trial = None;
        self.selection_write(serde_json::to_value(&state)?)?;
        observed(SelectionPhase::Reserved);
        let outcome = trial(&mut prepared, &candidate.release().version)?;
        observed(SelectionPhase::TrialFinished);
        let accepted = matches!(outcome, Trial::Accepted);
        if matches!(outcome, Trial::Uncertain) {
            return Err(anyhow::anyhow!(
                "trial teardown unconfirmed; pending retained"
            ));
        }
        if !accepted {
            state.pending = None;
            state.last_trial = Some(if matches!(outcome, Trial::SpawnFailed) {
                LastTrial::SpawnFailed
            } else {
                LastTrial::Rejected
            });
            self.selection_write(serde_json::to_value(state)?)?;
            return Err(anyhow::anyhow!("candidate informational trial refused"));
        }
        self.selection_state()?;
        let (rechecked, _) = self.retained_archive(&sha)?;
        ensure!(
            rechecked.envelope().payload == candidate.envelope().payload,
            "candidate changed after trial"
        );
        prepared.check()?;
        // Freshness, enrolled authority and policy are rechecked after the child
        // exits, immediately before committing the archive reference.
        let allowed = if rollback {
            self.rollback_policy(&candidate, manual)?
        } else {
            self.permits_activation(&candidate, manual)?
        };
        ensure!(allowed, "bundle policy changed before selection");
        state.prior = state.current.take();
        state.current = Some(candidate.envelope().clone());
        state.pending = None;
        state.last_trial = Some(LastTrial::Accepted);
        self.selection_write(serde_json::to_value(state)?)?;
        observed(SelectionPhase::Committed);
        self.selected()
    }
}
