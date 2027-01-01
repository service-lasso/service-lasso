//! Single-writer supervisor actor. Service custody is independent of API client lifetime.
pub use control::{
    admit_prior_after_stop, instance_catalog_id, native_bound_retired, native_bound_stopped,
    native_quiescent,
};
mod accounting;
mod restart_doctor;
pub use restart_doctor::{RestartDoctorClaim, RestartDoctorResult, RestartDoctorRun};
mod actions;
mod control;
mod service_reload;
mod worker_guard;
pub use worker_guard::WorkerGuard;
pub mod commands;
pub(crate) mod http_history;
pub use actions::{CommandInput, CommandOrigin, supported_run_permissions};
mod doctor;
pub use doctor::{DoctorClaim, DoctorResult, DoctorRun};
#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod generated_config;
pub mod inbox;
pub mod metrics;
mod orchestration;
mod setup;
pub use setup::SetupState;
pub mod terminal;

mod releases;
pub mod update_hooks;

mod broker_setup;
pub use broker_setup::BrokerProbe;

mod update_policy;
use crate::{
    config::Config,
    history::{self, History, Reason},
    manifest::{Inventory, part, plain},
};
use anyhow::{Context, Result, bail, ensure};
use lasso_catalog::{Host, Installer, resolve};
use lasso_process::{LaunchSpec, OwnedService};
use lasso_state::{Change, Workspace};
pub use orchestration::RuntimeAction;
pub use releases::ReleaseAction;
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

mod audit_history;
#[cfg(debug_assertions)]
mod echo_observation;
mod editor;
mod login;
mod metadata;
mod queue;
mod retention;
pub use editor::prepare_catalog;
const KEY: &str = "lifecycle-v1";
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restart_doctor_epoch: Option<u8>,
    #[serde(
        default,
        rename = "metricsEpoch",
        skip_serializing_if = "Option::is_none"
    )]
    metrics_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login_audit: Option<login::Journal>,
    #[serde(
        default,
        rename = "actionsEpoch",
        skip_serializing_if = "Option::is_none"
    )]
    actions_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queue: Option<queue::Queue>,
    // Old readers reject this field instead of forgetting archived idempotency keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    retired_segments: Vec<String>,
    root: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inbox_epoch: Option<String>,
    digest: String,
    desired: BTreeSet<String>,
    installed: BTreeMap<String, String>,
    #[serde(default)]
    selections: BTreeMap<String, String>,
    #[serde(default)]
    data_paths: BTreeMap<String, String>,
    phase: String,
    pending: Option<String>,
    attempts: BTreeMap<String, u32>,
    #[serde(default)]
    suspended: BTreeSet<String>,
    #[serde(default)]
    owners: BTreeMap<String, u32>,
    #[serde(default)]
    launches: BTreeMap<String, u64>,
    #[serde(default)]
    receipts: BTreeMap<String, Receipt>,
    #[serde(default)]
    audit: std::collections::VecDeque<V>,
    #[serde(default)]
    history: audit_history::History,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    service: String,
    action: String,
    digest: String,
    outcome: Option<String>,
}
struct Running {
    since: Instant,
    process: terminal::Process,
    config: Config,
    failures: u64,
    probe_at: Instant,
    http_history: http_history::History,
}
pub struct Runtime {
    metrics: Option<metrics::MetricsLedger>,
    broker_profile: bool,
    broker_probe: Option<BrokerProbe>,
    commands: commands::Journal,
    retention: retention::Retention,
    pub inventory: Inventory,
    workspace: Workspace,
    releases: BTreeMap<String, releases::Release>,
    release_snapshots: BTreeMap<String, releases::Snapshot>,
    restart_doctors: restart_doctor::Ledger,
    saved: Saved,
    history: History,
    revision: u64,
    live: BTreeMap<String, Running>,
    base: PathBuf,
    inbox: inbox::Source,
    workspace_root: PathBuf,
    physical_root: PathBuf,
    custodian: PathBuf,
    order: Vec<String>,
    failed_launches: BTreeSet<String>,
    retry: BTreeMap<String, Instant>,
    fresh_startup: bool,
    deferred_reconciliation: bool,
    setup_task: Option<setup::SelectedSetup>,
    blocked: bool,
    observer: fn(&str),
    // Retain catalog custody until all live service handles have been dropped.
    editor: Option<editor::Editor>,
}
fn directory(root: &Path, name: &str) -> Result<PathBuf> {
    part(name)?;
    let p = root.join(name);
    match fs::create_dir(&p) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    plain(&p, true)?;
    Ok(p)
}
fn service_base(sl: &Path, guard_active: bool) -> Result<PathBuf> {
    let state = sl.join("native-state");
    if guard_active {
        let base = state.join("services");
        plain(&base, true)?;
        Ok(base)
    } else {
        directory(&state, "services")
    }
}

fn selection_id(m: &V) -> Result<String> {
    use sha2::{Digest, Sha256};
    let s = catalog(resolve(m, &Host::current()))?;
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&s)?)))
}
fn catalog<T>(v: lasso_catalog::Result<T>) -> Result<T> {
    v.map_err(|error| {
        if let Some(fetch) = error.downcast_ref::<lasso_catalog::FetchFailure>() {
            anyhow::anyhow!(fetch.to_string())
        } else {
            anyhow::anyhow!("catalog admission or verification failed")
        }
    })
}
#[derive(Default)]
struct OpenOptions<'a> {
    custody: Option<&'a lasso_state::CommandCustody>,
    profile: Option<Option<BrokerProbe>>,
    continuation: Option<&'a lasso_state::HttpContinuation>,
}
impl Runtime {
    pub fn open(root: &Path, services: &Path, custodian: &Path) -> Result<Self> {
        Self::open_checked(root, services, custodian, false, |rt| {
            rt.verify_coverage(&commands::Coverage::default())
        })
        .map(|(runtime, _)| runtime)
    }
    pub fn open_writable(root: &Path, services: &Path, custodian: &Path) -> Result<Self> {
        Self::open_checked(root, services, custodian, true, |rt| {
            rt.verify_coverage(&commands::Coverage::default())
        })
        .map(|(runtime, _)| runtime)
    }
    pub fn open_custody(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        custody: &lasso_state::CommandCustody,
    ) -> Result<Self> {
        Self::open_custody_checked(root, services, custodian, writable, custody, |rt| {
            rt.verify_coverage(&commands::Coverage::default())
        })
        .map(|(runtime, _)| runtime)
    }
    /// Validate linked readers under the runtime lease before reconciliation.
    pub fn open_broker(
        root: &Path,
        services: &Path,
        custodian: &Path,
        probe: Option<BrokerProbe>,
    ) -> Result<Self> {
        Self::open_broker_checked(root, services, custodian, probe, |rt| {
            rt.verify_coverage(&commands::Coverage::default())
        })
        .map(|(rt, _)| rt)
    }
    pub fn open_broker_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        probe: Option<BrokerProbe>,
        admit: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        Self::open_profile(
            root,
            services,
            custodian,
            false,
            OpenOptions {
                profile: Some(probe),
                ..Default::default()
            },
            admit,
        )
    }
    pub fn open_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        admit: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        Self::open_profile(
            root,
            services,
            custodian,
            writable,
            OpenOptions::default(),
            admit,
        )
    }
    /// Admit the exact parent-held command lock and validate linked readers.
    pub fn open_custody_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        custody: &lasso_state::CommandCustody,
        admit: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        custody.admitted(root)?;
        Self::open_profile(
            root,
            services,
            custodian,
            writable,
            OpenOptions {
                custody: Some(custody),
                ..Default::default()
            },
            admit,
        )
    }
    pub fn open_continuation_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        proof: &lasso_state::HttpContinuation,
        admit: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        Self::open_profile(
            root,
            services,
            custodian,
            false,
            OpenOptions {
                continuation: Some(proof),
                ..Default::default()
            },
            admit,
        )
    }
    pub fn open_broker_continuation_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        probe: Option<BrokerProbe>,
        proof: &lasso_state::HttpContinuation,
        admit: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        Self::open_profile(
            root,
            services,
            custodian,
            false,
            OpenOptions {
                profile: Some(probe),
                continuation: Some(proof),
                ..Default::default()
            },
            admit,
        )
    }
    /// Acquire and validate linked journal readers under the native lease
    /// before any desired service is recovered. The caller keeps their leases.
    fn open_profile<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        options: OpenOptions<'_>,
        admit: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        let OpenOptions {
            custody,
            profile,
            continuation,
        } = options;
        let broker_profile = profile.is_some();
        ensure!(
            root.is_absolute() && services.is_absolute() && custodian.is_absolute(),
            "explicit absolute paths required"
        );
        plain(custodian, false)?;
        let inventory = Inventory::load(services)?;
        inventory.verify_lock()?;
        let order = inventory.graph.global().map_err(anyhow::Error::msg)?;
        // A dedicated native root must not alias an existing TypeScript workspace.
        plain(root, true)?;
        let absolute = root.canonicalize()?;
        ensure!(
            !inventory.root.starts_with(&absolute) && !absolute.starts_with(&inventory.root),
            "overlapping workspace roots"
        );
        for e in fs::read_dir(root)? {
            ensure!(
                e?.file_name() == ".service-lasso",
                "dedicated native workspace required"
            )
        }
        let sl = root.join(".service-lasso");
        if !broker_profile && sl.try_exists()? {
            plain(&sl, true)?;
            for e in fs::read_dir(&sl)? {
                let name = e?.file_name();
                if name == "workspace-command.lock" {
                    custody
                        .ok_or_else(|| anyhow::anyhow!("explicit native command custody required"))?
                        .admitted(root)?;
                } else {
                    ensure!(
                        name == "native-state"
                            || (continuation.is_some() && name == "native-instance.json"),
                        "legacy state requires migration"
                    );
                }
            }
        }
        let (mut workspace, guard_active) = if let Some(probe) = &profile {
            let ws = if let Some(proof) = continuation {
                lasso_state::open_generated_broker_continuation(root, services, proof)?
            } else {
                lasso_state::open_generated_broker_workspace(root)?
            };
            match ws.broker_setup_state()? {
                lasso_state::BrokerSetupState::Fresh => {
                    ensure!(
                        probe.is_none() && continuation.is_none(),
                        "unsupported Fresh Broker continuation"
                    )
                }
                lasso_state::BrokerSetupState::Initialized => {
                    let probe = probe.as_ref().context("missing Broker probe")?;
                    if continuation.is_none() {
                        probe.verify(&ws)?;
                    }
                }
            }
            (ws, continuation.is_some())
        } else {
            let (ws, guard_active) = if let Some(proof) = continuation {
                (proof.acquire(root, services)?, true)
            } else {
                Workspace::open_runtime(root)?
            };
            ensure!(
                ws.read("broker-enrollment")?.is_none(),
                "generated workspace requires explicit Broker profile"
            );
            (ws, guard_active)
        };
        ensure!(
            !guard_active || (!writable && custody.is_none() && continuation.is_some()),
            "worker recovery profile unsupported"
        );
        if let Some(custody) = custody {
            custody.admitted(root)?;
        }
        control::validate(&workspace)?;
        let recovery =
            worker_guard::recovery_candidate(&workspace, root, &inventory, guard_active)?;
        let saved_value = workspace.read(KEY)?;
        let had_lifecycle = saved_value.is_some();
        ensure!(
            continuation.is_none() || had_lifecycle,
            "supervised lifecycle missing"
        );
        let mut saved: Saved = match saved_value {
            Some(value) => serde_json::from_value(value)?,
            None => Saved {
                root: inventory.root.clone(),
                digest: inventory.digest.clone(),
                ..Default::default()
            },
        };
        if let Some(auth) = &saved.login_audit {
            auth.validate()?;
        }
        ensure!(
            saved.queue.as_ref().is_none_or(queue::Queue::valid),
            "invalid operator queue"
        );
        ensure!(
            saved.root == inventory.root,
            "workspace bound to different catalog"
        );
        let mut editor = if writable {
            Some(editor::Editor::open(root, services)?)
        } else {
            editor::Editor::immutable(services)?;
            None
        };
        if let Some(editor) = editor.as_mut() {
            editor.recover(&mut workspace, &mut saved, &inventory)?;
        }
        let revision = workspace.generation()?;
        ensure!(
            saved.digest == inventory.digest || saved.desired.is_empty(),
            "catalog changed with active intent"
        );
        let retention = retention::Retention::load(&workspace, &saved.retired_segments)?;
        saved.history.verified(&workspace)?;
        let base = service_base(&sl, guard_active)?;
        reconcile(&base, &saved.owners, !guard_active)?;
        if guard_active && broker_profile {
            profile
                .as_ref()
                .and_then(Option::as_ref)
                .context("missing Broker probe")?
                .verify(&workspace)?;
        }
        for key in saved.data_paths.values() {
            part(key)?;
        }
        let mut inbox = inbox::Source::load(workspace.read(inbox::KEY)?);
        if saved.inbox_epoch.as_deref() != Some(inbox::EPOCH) {
            if !had_lifecycle && inbox.pristine() {
                saved.inbox_epoch = Some(inbox::EPOCH.into());
            } else {
                inbox = inbox::Source::load(None);
            }
        }
        let commands = commands::Journal::open(&workspace, &saved)?;
        let restored_metrics = accounting::restore(&workspace, &saved).ok().flatten();
        let mut runtime = Self {
            commands,
            metrics: restored_metrics,
            broker_profile,
            broker_probe: profile.flatten(),
            editor,
            retention,
            releases: BTreeMap::new(),
            release_snapshots: releases::load_snapshots(&workspace)?,
            restart_doctors: restart_doctor::load(&workspace, saved.restart_doctor_epoch)?,
            history: History::load(workspace.read(history::KEY)?)?,
            inbox,
            workspace,
            fresh_startup: (saved.phase == "stopped" || (broker_profile && !had_lifecycle))
                && saved.desired.is_empty()
                && saved.suspended.is_empty()
                && saved.owners.is_empty(),
            saved,
            revision,
            base,
            workspace_root: root.to_owned(),
            physical_root: absolute,
            order,
            inventory,
            custodian: custodian.to_owned(),
            live: BTreeMap::new(),
            failed_launches: BTreeSet::new(),
            retry: BTreeMap::new(),
            deferred_reconciliation: continuation.is_some(),
            setup_task: None,
            blocked: false,
            observer: |_| {},
        };
        if runtime.saved.digest != runtime.inventory.digest {
            runtime.saved.installed.retain(|id, _| {
                runtime.inventory.services.get(id).is_some_and(|m| {
                    selection_id(m)
                        .ok()
                        .as_ref()
                        .is_some_and(|pin| runtime.saved.selections.get(id) == Some(pin))
                })
            });
            runtime.saved.digest = runtime.inventory.digest.clone();
        }
        if let Some(custody) = custody {
            custody.admitted(root)?;
        }
        runtime.validate_restart_doctor_links()?;
        let readers = admit(&runtime)?;
        if let Some((binding, held)) = recovery {
            continuation
                .context("missing retained supervisor")?
                .recheck(&runtime.workspace, services)?;
            worker_guard::retire_recovered(
                &mut runtime.workspace,
                root,
                &runtime.inventory,
                &binding,
                &held,
            )?;
            runtime.revision = runtime.workspace.generation()?;
        }
        if let Some(custody) = custody {
            custody.admitted(root)?;
        }
        if runtime.recover_restart_doctors()? {
            runtime.blocked = true;
            bail!("restart Doctor recovery remains unresolved");
        }
        if runtime.deferred_reconciliation {
            return Ok((runtime, readers));
        }
        runtime.finish_startup_reconciliation()?;
        Ok((runtime, readers))
    }
    fn finish_startup_reconciliation(&mut self) -> Result<()> {
        let unresolved_doctor = self.recover_doctors()?;
        self.recover_commands()?;
        let unresolved_command = self.commands_pending();
        self.reconcile_releases()?;
        self.saved.owners.clear();
        self.audit_projection()?;
        if self.broker_profile && self.broker_pristine() {
            return Ok(());
        }
        self.persist("preflight_reconciliation", None)?;
        let desired = self.saved.desired.clone();
        for id in desired
            .into_iter()
            .filter(|_| !unresolved_doctor && !unresolved_command)
        {
            if !self
                .inventory
                .order(&id)?
                .iter()
                .any(|k| self.saved.suspended.contains(k))
            {
                self.start(&id)?;
            }
        }
        self.persist("generation_committed", None)?;
        if unresolved_doctor {
            self.blocked = true;
        }
        Ok(())
    }
    /// Receives durable phase names, never manifest or service data.
    pub fn observe(&mut self, observer: fn(&str)) {
        self.observer = observer;
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Operator operations share the supervisor lease and generation. No client
    /// controls record names or receives a general workspace write primitive.
    pub fn operations(&self) -> Result<Option<V>> {
        ensure!(!self.blocked, "reopen required");
        Ok(self.workspace.read("operator-operations-v1")?)
    }
    /// Estimate against every document under this lease. Reserve room for
    /// the effect receipt, audit, terminal transition and per-service state.
    pub fn operations_fit(&self, value: &V, reserve: usize) -> Result<bool> {
        ensure!(!self.blocked, "reopen required");
        let mut snapshot = self.workspace.snapshot()?;
        ensure!(
            snapshot.generation == self.revision,
            "stale operator generation"
        );
        snapshot.generation = u64::MAX;
        snapshot
            .documents
            .insert("operator-operations-v1".into(), value.clone());
        Ok(value.is_object()
            && snapshot.documents.len() <= 128
            && serde_json::to_vec(&snapshot)?.len().saturating_add(reserve)
                <= lasso_state::MAX_NATIVE_BYTES)
    }
    pub fn commit_operations(&mut self, expected: u64, value: V) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && expected == self.revision,
            "stale operator generation"
        );
        ensure!(self.operations_fit(&value, 0)?, "invalid operation state");
        let pristine = self.metrics_pristine();
        self.admit_metrics()?;
        let mut changes = vec![Change::put("operator-operations-v1", value)];
        if pristine {
            self.attach_metrics(&mut changes)?;
            changes.push(Change::put(KEY, serde_json::to_value(&self.saved)?));
        }
        let next = self.workspace.commit(expected, changes);
        if next.is_err() {
            self.blocked = true;
        }
        self.revision = next?;
        Ok(())
    }
    /// Reads the fixed trust document under the native owner lease. Its schema
    /// and authority must be validated by the caller before any use.
    pub fn trust_document(&self) -> Result<Option<V>> {
        ensure!(!self.blocked, "reopen required");
        Ok(self.workspace.read("trust-state-v1")?)
    }
    /// Replaces only the fixed trust document at the current owner generation.
    /// In-process callers must supply a validated document; this is not an
    /// approval decision or a general workspace write API.
    pub fn commit_trust_document(&mut self, expected: u64, value: V) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && expected == self.revision,
            "stale trust generation"
        );
        ensure!(
            value.is_object() && serde_json::to_vec(&value)?.len() <= 128 * 1024,
            "invalid trust document"
        );
        let mut snapshot = self.workspace.snapshot()?;
        ensure!(snapshot.generation == expected, "stale trust generation");
        snapshot.generation = u64::MAX;
        snapshot
            .documents
            .insert("trust-state-v1".into(), value.clone());
        ensure!(
            snapshot.documents.len() <= 128
                && serde_json::to_vec(&snapshot)?.len() <= lasso_state::MAX_NATIVE_BYTES,
            "trust document exceeds workspace quota"
        );
        let next = self
            .workspace
            .commit(expected, vec![Change::put("trust-state-v1", value)]);
        if next.is_err() {
            self.blocked = true;
        }
        self.revision = next?;
        Ok(())
    }
    pub fn running(&self, id: &str) -> bool {
        self.live.contains_key(id)
    }
    fn dependency_ready(&self, id: &str) -> bool {
        let Some(manifest) = self.inventory.services.get(id) else {
            return false;
        };
        if manifest["role"] != "provider" {
            return self.running(id);
        }
        (|| -> Result<()> {
            validate_policy(manifest)?;
            let cfg = self.config_for_run(id)?;
            self.verify_run(id, &cfg)?;
            self.command(id)?;
            Ok(())
        })()
        .is_ok()
    }
    fn persist(&mut self, phase: &str, id: Option<&str>) -> Result<()> {
        ensure!(!self.blocked, "reopen required");
        self.admit_metrics()?;
        self.saved.phase = phase.into();
        self.saved.pending = id.map(str::to_owned);

        let mut changes = vec![Change::put(KEY, serde_json::to_value(&self.saved)?)];
        self.attach_metrics(&mut changes)?;
        if let Some(value) = self.inbox.document()? {
            changes.push(Change::put(inbox::KEY, value));
        }
        if !self.history.is_empty() {
            changes.push(Change::put(
                history::KEY,
                serde_json::to_value(&self.history)?,
            ));
        }
        if !self.releases.is_empty() || self.workspace.read(releases::RELEASES)?.is_some() {
            changes.push(Change::put(
                releases::RELEASES,
                serde_json::to_value(&self.releases)?,
            ));
        }
        if !self.release_snapshots.is_empty() || self.workspace.read(releases::SNAPSHOTS)?.is_some()
        {
            changes.push(Change::put(
                releases::SNAPSHOTS,
                serde_json::to_value(&self.release_snapshots)?,
            ));
        }
        if self.saved.restart_doctor_epoch.is_some() {
            changes.push(Change::put(
                restart_doctor::KEY,
                serde_json::to_value(&self.restart_doctors)?,
            ));
        }
        let observer = self.observer;
        let observe = |phase| observer(&format!("persistence:{phase:?}"));
        let next = if self.saved.restart_doctor_epoch.is_some() {
            self.workspace.commit_observed_with_minimum_reader(
                self.revision,
                changes,
                restart_doctor::READER_VERSION,
                observe,
            )
        } else {
            self.workspace
                .commit_observed(self.revision, changes, observe)
        };
        if next.is_err() {
            self.blocked = true
        }
        self.revision = next?;
        (self.observer)(phase);
        Ok(())
    }
    fn validate_current(&self) -> Result<()> {
        let current = Inventory::load(&self.inventory.root)?;
        current.verify_lock()?;
        ensure!(
            current.digest == self.inventory.digest,
            "manifest drift requires review"
        );
        Ok(())
    }
    fn acquire(&self, id: &str, offline: bool) -> Result<lasso_catalog::Receipt> {
        let selection = self.active_selection(id)?;
        let cache = directory(&self.base, "artifacts")?;
        let acquired = catalog(Installer::new(&cache))?.acquire(&selection, true, offline);
        #[cfg(debug_assertions)]
        if id == "echo-service"
            && let Err(error) = &acquired
            && std::env::var_os("LASSO_TRIAL_ECHO_OBSERVATION").as_deref()
                == Some(std::ffi::OsStr::new("1"))
        {
            echo_observation::report(error.as_ref(), std::io::stderr());
        }
        catalog(acquired)
    }
    pub fn can_install(&self, id: &str) -> bool {
        !self.running(id)
            && !self.retry.contains_key(id)
            && self
                .inventory
                .services
                .get(id)
                .is_some_and(|m| resolve(m, &Host::current()).is_ok())
    }
    fn install(&mut self, id: &str, offline: bool) -> Result<V> {
        ensure!(
            self.can_install(id),
            "requires a stopped service with a valid artifact"
        );
        self.validate_current()?;
        let receipt = self.acquire(id, offline)?;
        self.saved
            .selections
            .insert(id.into(), selection_id(&self.inventory.services[id])?);
        self.saved
            .installed
            .insert(id.into(), receipt.sha256.clone());
        self.persist("installed", Some(id))?;
        let state = self.status(id)?;
        Ok(
            json!({"serviceId":id,"sha256":receipt.sha256,"reused":receipt.reused,"size":receipt.size,
                "installed":state["installed"],"configured":state["configured"],"running":state["running"]}),
        )
    }
    /// Only a new version or release selection for the same stopped service
    /// can be admitted here. Changes to policy or the graph need a fresh owner.
    fn update(&mut self, id: &str, offline: bool) -> Result<V> {
        ensure!(
            !self.running(id) && !self.retry.contains_key(id) && !self.saved.desired.contains(id),
            "stop before updating"
        );
        let next = Inventory::load(&self.inventory.root)?;
        next.verify_lock()?;
        ensure!(
            next.services.len() == self.inventory.services.len()
                && self
                    .inventory
                    .services
                    .iter()
                    .all(|(k, v)| k == id || next.services.get(k) == Some(v)),
            "unrelated catalog change"
        );
        let old = &self.inventory.services[id];
        let m = next.services.get(id).context("removed service")?;
        let stable = |m: &V| {
            let mut value = m.clone();
            if let Some(o) = value.as_object_mut() {
                o.remove("version");
                o.remove("artifact");
            }
            value
        };
        ensure!(
            old["artifact"].is_object()
                && stable(m) == stable(old)
                && m["artifact"]["source"]["repo"] == old["artifact"]["source"]["repo"],
            "update changed service authority"
        );
        let selection = catalog(resolve(m, &Host::current()))?;
        let cache = directory(&self.base, "artifacts")?;
        let receipt = catalog(catalog(Installer::new(&cache))?.acquire(&selection, true, offline))?;
        ensure!(
            next.digest == Inventory::load(&self.inventory.root)?.digest,
            "catalog changed during acquisition"
        );
        next.verify_lock()?;
        self.saved.selections.insert(id.into(), selection_id(m)?);
        self.saved
            .installed
            .insert(id.into(), receipt.sha256.clone());
        self.saved.digest = next.digest.clone();
        self.releases.remove(id);
        self.inventory = next;
        self.history.update(id, true);
        self.inbox_fact("update_installed", id, inbox::Fact::UpdateInstalled)?;
        self.persist("updated", Some(id))?;
        Ok(
            json!({"serviceId":id,"sha256":receipt.sha256,"reused":receipt.reused,"size":receipt.size}),
        )
    }
    fn command(&self, id: &str) -> Result<(PathBuf, Vec<String>)> {
        let m = &self.inventory.services[id];
        if let Some((provider_id, _)) = crate::provider::selected(m, &self.inventory.services)? {
            let config = self.config_for_run(provider_id)?;
            self.verify_run(provider_id, &config)
                .context("provider not configured")?;
            let (program, _) = self.command(provider_id)?;
            let args = m
                .get("args")
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()?
                .unwrap_or_default();
            return Ok((program, args));
        }
        if m.get("artifact").is_some() {
            let expected = self
                .saved
                .installed
                .get(id)
                .context("explicit installation required")?;
            let receipt = self.acquire(id, true)?;
            ensure!(*expected == receipt.sha256, "installed digest changed");
            return Ok((receipt.command, receipt.args));
        }
        let exe = m["executable"].as_str().context("missing executable")?;
        let path = PathBuf::from(exe);
        let program = if path.is_absolute() {
            path
        } else {
            let mut p = self.inventory.root.join(id);
            for segment in exe.strip_prefix("./").unwrap_or(exe).split('/') {
                part(segment)?;
                p.push(segment);
                ensure!(
                    !fs::symlink_metadata(&p)?.file_type().is_symlink(),
                    "redirected program"
                )
            }
            p
        };
        plain(&program, false)?;
        let args = match m.get("args") {
            None => vec![],
            Some(a) => serde_json::from_value(a.clone())?,
        };
        Ok((program, args))
    }
    fn config_for_run(&self, id: &str) -> Result<Config> {
        self.config_for_ports(id, self.live.get(id).map(|run| run.config.ports.as_slice()))
    }
    fn config_for_ports(&self, id: &str, ports: Option<&[std::net::SocketAddr]>) -> Result<Config> {
        let key = self
            .saved
            .data_paths
            .get(id)
            .unwrap_or(&self.inventory.digest);
        part(key)?;
        let cwd = self.base.join("run").join(id).join(key);
        let mut manifest = self.inventory.services[id].clone();
        if let Some((provider_id, provider)) =
            crate::provider::selected(&manifest, &self.inventory.services)?
        {
            let provider_config = self.config_for_run(provider_id)?;
            self.verify_run(provider_id, &provider_config)
                .context("provider not configured")?;
            // Only declared provider env is inherited. Runtime path/identity variables
            // are recomputed for the consumer, and its explicit overrides win.
            let mut environment = serde_json::Map::new();
            if let Some(values) = provider.get("env") {
                for key in values.as_object().context("invalid provider env")?.keys() {
                    environment.insert(key.clone(), V::String(provider_config.env[key].clone()));
                }
            }
            if provider.get("globalenv").is_some() {
                let receipt = self.acquire(provider_id, true)?;
                ensure!(
                    self.saved.installed.get(provider_id) == Some(&receipt.sha256),
                    "provider installation changed"
                );
                crate::provider::bind_aliases(provider, &receipt, &mut environment)?;
            }
            if let Some(values) = manifest.get("env") {
                environment.extend(values.as_object().context("invalid consumer env")?.clone());
            }
            manifest["env"] = V::Object(environment);
        }
        if let Some(ports) = ports {
            crate::endpoints::project(&mut manifest, ports)?;
        }
        Config::with_root(&manifest, Some(&cwd))
    }
    fn run_path(&self, id: &str) -> PathBuf {
        self.base.join("run").join(id).join(
            self.saved
                .data_paths
                .get(id)
                .unwrap_or(&self.inventory.digest),
        )
    }
    /// The policy child receives only the closed counts wrapper, never ledger items.
    pub fn inbox_counts(&self) -> Result<V> {
        ensure!(!self.blocked, "Inbox source unavailable");
        ensure!(
            self.workspace.generation()? == self.revision
                && self.workspace.read(inbox::KEY)? == self.inbox.document()?,
            "Inbox committed source changed"
        );
        self.inbox.counts()
    }
    pub fn transition_inbox(
        &mut self,
        expected: u64,
        id: &str,
        action: inbox::Transition,
    ) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && expected == self.revision,
            "stale Inbox generation"
        );
        let mut proposed = self.inbox.clone();
        if proposed.transition(id, action)? {
            ensure!(proposed.available(), "Inbox capacity unavailable");
            self.commit_inbox_change(proposed, "inbox_transition")?;
        }
        Ok(())
    }
    /// Trusted producer callback only; deliberately absent from policy dispatch.
    pub fn observe_inbox_fact(&mut self, expected: u64, id: &str, fact: inbox::Fact) -> Result<()> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && expected == self.revision && self.inbox.available(),
            "Inbox source unavailable or stale"
        );
        ensure!(
            id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid Inbox producer correlation"
        );
        use sha2::{Digest, Sha256};
        let identity = format!(
            "{:x}",
            Sha256::digest(format!("native-inbox:producer-observation:{id}").as_bytes())
        );
        let mut proposed = self.inbox.clone();
        if proposed.record(&identity, fact)? {
            ensure!(proposed.available(), "Inbox capacity unavailable");
            self.commit_inbox_change(proposed, "inbox_observed")?;
        }
        ensure!(self.inbox.available(), "Inbox capacity unavailable");
        Ok(())
    }
    fn commit_inbox_change(&mut self, proposed: inbox::Source, phase: &str) -> Result<()> {
        let prior_saved = self.saved.clone();
        let prior_metrics = self.metrics.clone();
        self.admit_metrics()?;
        let prior_inbox = std::mem::replace(&mut self.inbox, proposed);
        if let Err(error) = self.persist(phase, None) {
            self.saved = prior_saved;
            self.metrics = prior_metrics;
            self.inbox = prior_inbox;
            return Err(error);
        }
        Ok(())
    }
    fn inbox_fact(&mut self, domain: &str, id: &str, fact: inbox::Fact) -> Result<()> {
        use sha2::{Digest, Sha256};
        let identity = format!(
            "{:x}",
            Sha256::digest(format!("native-inbox:{domain}:{id}:{}", self.revision).as_bytes())
        );
        self.inbox.record(&identity, fact)?;
        Ok(())
    }
    pub fn recovery_history(&self, id: &str) -> V {
        let Ok(doctor) = self.doctor_history(id) else {
            return V::Null;
        };
        let mut rows = self
            .history
            .recovery(id)
            .as_array()
            .cloned()
            .unwrap_or_default();
        rows.extend(doctor);
        rows.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
        json!(rows)
    }
    pub fn update_status(&self, id: &str) -> V {
        self.history.update_status(id)
    }
    pub fn config_drift(&self, id: &str) -> Result<V> {
        self.drift_report(id, false)
    }
    pub fn operator_drift(&self, id: &str) -> Result<V> {
        self.drift_report(id, true)
    }
    fn drift_report(&self, id: &str, details: bool) -> Result<V> {
        ensure!(self.inventory.services.contains_key(id), "unknown service");
        let mut drift = self.config_for_run(id)?.drift(
            &self.workspace_root,
            &self.run_path(id),
            id,
            details,
        )?;
        // Reference drift reports whether configuration was applied, separately
        // from whether those previously materialized files still match.
        drift["configured"] = json!(self.saved.data_paths.contains_key(id));
        Ok(drift)
    }
    fn verify_run(&self, id: &str, cfg: &Config) -> Result<()> {
        let cwd = self.run_path(id);
        // Validate every native ancestor before accessing declarations, including
        // the caller-selected root. Never follow a redirected run directory.
        let mut path = self.workspace_root.clone();
        plain(&path, true)?;
        for component in cwd.strip_prefix(&self.workspace_root)?.components() {
            path.push(component);
            plain(&path, true)?;
        }
        cfg.verify(&cwd)?;
        for name in ["data", ".state"] {
            plain(&cwd.join(name), true)?;
        }
        Ok(())
    }
    fn materialize(&mut self, id: &str, cfg: &Config) -> Result<PathBuf> {
        plain(&self.workspace_root, true)?;
        plain(&self.workspace_root.join(".service-lasso"), true)?;
        plain(
            &self.workspace_root.join(".service-lasso/native-state"),
            true,
        )?;
        plain(&self.base, true)?;
        let service = directory(&directory(&self.base, "run")?, id)?;
        let cwd = self.run_path(id);
        match fs::symlink_metadata(&cwd) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let stage = tempfile::tempdir_in(&service)?;
                cfg.materialize(stage.path())?;
                for name in ["data", ".state"] {
                    let path = stage.path().join(name);
                    match fs::create_dir(&path) {
                        Ok(()) => (),
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                        Err(e) => return Err(e.into()),
                    }
                    plain(&path, true)?;
                }
                fs::rename(stage.path(), &cwd)?;
            }
            Err(e) => return Err(e.into()),
            Ok(_) => (),
        }
        self.verify_run(id, cfg)?;
        self.saved
            .data_paths
            .entry(id.into())
            .or_insert_with(|| self.inventory.digest.clone());
        Ok(cwd)
    }
    fn configure(&mut self, id: &str) -> Result<V> {
        ensure!(
            !self.running(id) && !self.retry.contains_key(id) && !self.saved.desired.contains(id),
            "stop before configuration"
        );
        ensure!(
            self.inventory.services[id].get("artifact").is_none()
                || self.saved.installed.contains_key(id),
            "explicit installation required"
        );
        self.validate_current()?;
        if self.inventory.services[id].get("doctor").is_some() {
            validate_service_policy_with_doctor(&self.inventory.services[id])?;
            self.doctor_binding(id)?;
        } else {
            validate_policy(&self.inventory.services[id])?;
        }
        let cfg = self.config_for_run(id)?;
        if self.inventory.services[id]["role"] == "provider" {
            self.command(id)
                .context("provider executable unavailable")?;
        }
        self.materialize(id, &cfg)?;
        self.persist("configuration_materialized", Some(id))?;
        self.status(id)
    }
    pub fn launch_failed(&self, id: &str) -> bool {
        self.failed_launches.contains(id)
    }
    fn launch(&mut self, id: &str) -> Result<()> {
        self.launch_with_restart(id, false)
    }
    fn launch_with_restart(&mut self, id: &str, restart: bool) -> Result<()> {
        self.broker_effect_allowed()?;
        let outcome = self.try_launch(id, restart);
        if outcome.is_err() {
            self.failed_launches.insert(id.to_owned());
        } else {
            self.failed_launches.remove(id);
        }
        outcome
    }
    fn try_launch(&mut self, id: &str, restart: bool) -> Result<()> {
        self.try_launch_with_doctor(id, restart, None)
    }
    fn try_launch_with_doctor(
        &mut self,
        id: &str,
        restart: bool,
        admission: Option<&restart_doctor::LaunchAdmission<'_>>,
    ) -> Result<()> {
        if self.running(id) {
            return Ok(());
        }
        self.persist("preflight_reconciliation", Some(id))?;
        let mut cfg = self.config_for_ports(id, None)?;
        if let Some(admission) = admission {
            self.verify_restart_launch(id, admission, None)?;
            validate_service_policy_with_doctor(&self.inventory.services[id])?;
        } else {
            validate_policy(&self.inventory.services[id])?;
        }
        let held = crate::endpoints::reserve(&self.inventory.services[id], &cfg.ports)?;
        let selected = held
            .iter()
            .map(|socket| socket.local_addr())
            .collect::<std::io::Result<Vec<_>>>()?;
        if selected != cfg.ports {
            cfg = self.config_for_ports(id, Some(&selected))?;
            ensure!(cfg.ports == selected, "endpoint reservation changed");
        }
        let (program, args) = self.command(id)?;
        let args = if let Some(line) =
            crate::commandline::select(&self.inventory.services[id], crate::manifest::host().0)?
        {
            setup::native_program(&program)?;
            #[cfg(windows)]
            ensure!(
                program
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("exe")),
                "native executable required"
            );
            cfg.commandline(line)?
        } else {
            cfg.args(&args)?
        };
        self.persist("allocation_reserved", Some(id))?;
        let cwd = self.materialize(id, &cfg)?;
        let service = self.base.join("run").join(id);
        let spec = LaunchSpec {
            program,
            args,
            cwd,
            env: cfg.env.clone(),
            ports: cfg.ports.clone(),
            health: None,
            log_capacity: 16384,
            startup_timeout_ms: 5000,
            lease_path: Some(service.join("custody.lock")),
        };
        let tracked = if let Some(m) = &mut self.metrics {
            if m.is_unavailable(id)? {
                false
            } else {
                m.reserve_launch(id, restart)?;
                true
            }
        } else {
            false
        };
        self.persist("configuration_materialized", Some(id))?;
        if let Some(admission) = admission {
            self.verify_restart_launch(id, admission, Some(&cfg))?;
        }
        drop(held);
        let started = Instant::now();
        let mut process =
            match terminal::Process::start(&self.custodian, spec, &self.inventory.services[id]) {
                Ok(process) => process,
                Err(error) => {
                    if tracked {
                        self.metrics
                            .as_mut()
                            .context("metrics source unavailable")?
                            .launch_failed(id, metrics::LaunchFailure::Uncertain)?;
                    }
                    return Err(error);
                }
            };
        self.persist("process_spawned", Some(id))?;
        let pid = process.status()?.pid;
        self.saved.owners.insert(id.into(), pid);
        if tracked {
            self.metrics
                .as_mut()
                .context("metrics source unavailable")?
                .launched(id, pid, &accounting::now())?;
        }
        self.persist("ownership_persisted", Some(id))?;
        cfg.wait_ready(|| Ok(process.status()?.running))?;
        self.persist("owned_readiness_proven", Some(id))?;
        self.retry.remove(id);
        let launches = self.saved.launches.entry(id.into()).or_default();
        *launches = launches
            .checked_add(1)
            .context("launch counter exhausted")?;
        self.live.insert(
            id.into(),
            Running {
                process,
                config: cfg,
                since: started,
                failures: 0,
                http_history: Default::default(),
                probe_at: Instant::now()
                    + Duration::from_secs(
                        self.inventory.services[id]["monitoring"]["startupGraceSeconds"]
                            .as_u64()
                            .unwrap_or(0),
                    ),
            },
        );
        Ok(())
    }
    fn start(&mut self, id: &str) -> Result<()> {
        self.start_with_restart(id, false)
    }
    fn start_with_restart(&mut self, id: &str, restart: bool) -> Result<()> {
        let outcome = self.start_plan(id, restart);
        if outcome.is_err() {
            self.failed_launches.insert(id.to_owned());
        } else {
            self.failed_launches.remove(id);
        }
        outcome
    }
    fn start_plan(&mut self, id: &str, restart: bool) -> Result<()> {
        self.validate_current()?;
        let plan = self.inventory.order(id)?;
        // Check every target before any dependency gets a process or files.
        for key in &plan {
            validate_policy(&self.inventory.services[key])?;
            self.config_for_run(key)?;
            self.command(key)?;
        }
        let mut started = Vec::<String>::new();
        for key in plan {
            if self.inventory.services[&key]["role"] == "provider" {
                continue;
            }
            if self.running(&key) {
                continue;
            }
            if let Err(failure) = self.launch_with_restart(&key, restart && key == id) {
                for other in started.iter().rev() {
                    self.terminate(other)?;
                }
                self.persist("rolled_back", Some(id))?;
                return Err(failure);
            }
            started.push(key);
        }
        for key in self.inventory.order(id)? {
            self.saved.suspended.remove(&key);
        }
        self.saved.desired.insert(id.into());
        self.persist("generation_committed", None)
    }
    fn terminate(&mut self, id: &str) -> Result<()> {
        self.finish_process(id, metrics::Termination::Stopped)
    }
    /// The same ordered release set drives confirmation and effect.
    pub fn stop_targets(&self, id: &str) -> Result<Vec<String>> {
        ensure!(self.inventory.services.contains_key(id), "unknown service");
        let mut required = BTreeSet::new();
        for desired in &self.saved.desired {
            if desired != id {
                required.extend(self.inventory.order(desired)?);
            }
        }
        ensure!(!required.contains(id), "required by running service");
        let mut targets = vec![id.to_string()];
        targets.extend(
            self.order
                .iter()
                .rev()
                .filter(|key| {
                    key.as_str() != id
                        && !required.contains(*key)
                        && (self.live.contains_key(*key)
                            || self.retry.contains_key(*key)
                            || self.saved.owners.contains_key(*key))
                })
                .cloned(),
        );
        Ok(targets)
    }
    fn stop(&mut self, id: &str) -> Result<()> {
        let targets = self.stop_targets(id)?;
        // An exited dependency may no longer have a live process in the release
        // set. Retain its suspension only while another desired root needs it.
        let released = self.inventory.order(id)?;
        let mut retained = BTreeSet::new();
        for root in &self.saved.desired {
            if root != id {
                retained.extend(self.inventory.order(root)?);
            }
        }
        self.saved.desired.remove(id);
        for key in released {
            if !retained.contains(&key) {
                self.saved.suspended.remove(&key);
            }
        }
        self.persist("stopping", Some(id))?;
        for key in targets {
            self.terminate(&key)?;
        }
        self.persist("generation_committed", None)
    }
    pub fn shutdown(&mut self) -> Result<()> {
        if self.broker_profile && self.live.is_empty() && self.workspace.read(KEY)?.is_none() {
            return Ok(());
        }
        let setup_cleanup = self.drain_setup();
        let cleanup = self.stop_commands();
        self.saved.desired.clear();
        self.persist("stopping", None)?;
        for key in self.order.clone().into_iter().rev() {
            self.terminate(&key)?;
        }
        cleanup?;
        setup_cleanup?;
        self.persist("stopped", None)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub action: String,
    pub service_id: Option<String>,
    pub generation: Option<u64>,
    #[serde(default)]
    pub offline: bool,
}
impl Runtime {
    fn status(&mut self, id: &str) -> Result<V> {
        let installed = self.inventory.services[id].get("artifact").is_none()
            || self.saved.installed.contains_key(id);
        // Read only bounded declared files, never scan the run tree or reload
        // the catalog. Any missing, changed or redirected declaration fails closed.
        let configured = self
            .config_for_run(id)
            .and_then(|cfg| self.verify_run(id, &cfg))
            .is_ok();
        if self.inventory.services[id]["role"] == "provider" {
            return Ok(
                json!({"serviceId":id,"installed":installed,"configured":configured,"running":false,"healthy":installed && configured && self.command(id).is_ok(),"retryPending":false}),
            );
        }
        let restarts = self.saved.launches.get(id).map(|n| n.saturating_sub(1));
        let Some(r) = self.live.get_mut(id) else {
            return Ok(
                json!({"serviceId":id,"installed":installed,"configured":configured,"restartCount":restarts,"running":false,"healthy":false,"retryPending":self.retry.contains_key(id)}),
            );
        };
        let s = r.process.status()?;
        Ok(
            json!({"serviceId":id,"installed":installed,"configured":configured,"restartCount":restarts,"uptimeMs":r.since.elapsed().as_millis() as u64,"running":s.running,"pid":s.pid,"healthy":s.running && r.config.record_health(&mut r.http_history),"exitCode":s.exit_code}),
        )
    }
    /// Reserve a request before process effects. A lost response never grants
    /// permission to repeat an ambiguous effect after recovery.
    pub fn execute_once(&mut self, mut request: Request, key: &str) -> Result<V> {
        self.broker_effect_allowed()?;
        ensure!(
            !self.blocked && request.generation == Some(self.revision),
            "stale generation"
        );
        ensure!(
            key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
            "expected scoped operation digest"
        );
        let action = request.action.clone();
        ensure!(
            matches!(
                action.as_str(),
                "start" | "stop" | "restart" | "install" | "update" | "configure"
            ),
            "unsupported effect"
        );
        let id = request.service_id.clone().context("service id")?;
        ensure!(self.inventory.services.contains_key(&id), "unknown service");
        ensure!(!self.retired_operation(key), "operation archived");
        if let Some(r) = self.saved.receipts.get(key) {
            ensure!(
                r.service == id && r.action == action && r.digest == self.inventory.digest,
                "operation conflict"
            );
            return match &r.outcome {
                Some(result) if result != "failed" => Ok(serde_json::from_str(result)?),
                Some(_) => bail!("previously rejected operation"),
                None => bail!("operation pending reconciliation"),
            };
        }
        ensure!(
            self.saved.receipts.len() < 128,
            "operation ledger full, archival required"
        );
        self.audit_ready()?;
        self.saved.receipts.insert(
            key.into(),
            Receipt {
                service: id.clone(),
                action: action.clone(),
                digest: self.inventory.digest.clone(),
                outcome: None,
            },
        );
        self.persist("operation_reserved", Some(&id))?;
        request.generation = Some(self.revision);
        let result = self.dispatch(request);
        let receipt = self.saved.receipts.get_mut(key).unwrap();
        receipt.digest = self.inventory.digest.clone();
        receipt.outcome = Some(match &result {
            Ok(v) => serde_json::to_string(v)?,
            Err(_) => "failed".into(),
        });
        self.record_effect(&id, &action, key, result.is_ok())?;
        result
    }
    /// Return only the original public lifecycle flags. Never redispatch to
    /// reconstruct a response, even after the current service state changes.
    pub fn recorded_flags(&self, key: &str, id: &str, action: &str) -> Option<V> {
        let receipt = self.saved.receipts.get(key)?;
        if receipt.service != id
            || receipt.action != action
            || receipt.digest != self.inventory.digest
        {
            return None;
        }
        let v: V = serde_json::from_str(receipt.outcome.as_ref()?).ok()?;
        Some(
            json!({"serviceId":id,"installed":v["installed"].as_bool()?,"configured":v["configured"].as_bool()?,"running":v["running"].as_bool()?}),
        )
    }
    pub fn record_effect(&mut self, id: &str, action: &str, key: &str, ok: bool) -> Result<()> {
        self.broker_effect_allowed()?;
        self.record_effect_state(id, action, key, ok, true)
    }
    fn record_effect_state(
        &mut self,
        id: &str,
        action: &str,
        key: &str,
        ok: bool,
        record_history: bool,
    ) -> Result<()> {
        ensure!(
            self.inventory.services.contains_key(id)
                && matches!(
                    action,
                    "start" | "stop" | "restart" | "install" | "update" | "configure"
                )
                && key.len() <= 64
                && key.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid audit fields"
        );
        let row = json!({"at":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"serviceId":id,"action":action,"key":key,"ok":ok,"revision":self.revision});
        if let Err(error) = self.saved.history.append(&self.workspace, &row) {
            self.blocked = true;
            return Err(error);
        }
        if action == "restart" && record_history {
            self.history.restart(id, ok);
        }
        if !ok && action != "update" {
            // The immutable accepted effect identity makes replay a no-op.
            use sha2::{Digest, Sha256};
            let identity = format!(
                "{:x}",
                Sha256::digest(format!("native-inbox:failed-effect:{key}").as_bytes())
            );
            self.inbox.record(&identity, inbox::Fact::LifecycleFailed)?;
        }
        if self.saved.audit.len() >= 128 {
            self.saved.audit.pop_front();
        }
        self.saved.audit.push_back(row);
        self.persist("operation_recorded", Some(id))
    }
    pub fn audit(&self) -> &std::collections::VecDeque<V> {
        &self.saved.audit
    }
    /// Only the supervisor may consume this snapshot. Project and redact before transport.
    pub fn private_output(&mut self, id: &str) -> Result<lasso_process::Snapshot> {
        Ok(self
            .live
            .get_mut(id)
            .context("no active process")?
            .process
            .status()?)
    }
    pub fn physical_root(&self) -> &Path {
        &self.physical_root
    }
    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }
    pub fn dispatch(&mut self, request: Request) -> Result<V> {
        let id = request.service_id.as_deref().unwrap_or("");
        if request.action == "list" {
            let rows = self
                .order
                .clone()
                .iter()
                .map(|id| self.status(id))
                .collect::<Result<Vec<_>>>()?;
            return Ok(json!(rows));
        }
        ensure!(self.inventory.services.contains_key(id), "unknown service");
        match request.action.as_str() {
            "status" | "health" => return self.status(id),
            "logs" => {
                let s = self.private_output(id)?;
                // Raw output is private to the local owner pipe. It must never be forwarded as API output.
                return Ok(
                    json!({"stdout":String::from_utf8_lossy(&s.stdout),"stderr":String::from_utf8_lossy(&s.stderr),"stdoutDropped":s.stdout_dropped,"stderrDropped":s.stderr_dropped}),
                );
            }
            _ => (),
        }
        ensure!(!self.restart_doctor_busy(), "restart operation busy");
        self.broker_effect_allowed()?;
        self.audit_ready()?;
        ensure!(
            !self.blocked && request.generation == Some(self.revision),
            "stale generation or unavailable owner"
        );
        match request.action.as_str() {
            "configure" => return self.configure(id),
            "install" => return self.install(id, request.offline),
            "update" => {
                let outcome = self.update(id, request.offline);
                if outcome.is_err() && !self.blocked {
                    self.history.update(id, false);
                    self.inbox_fact("update_failed", id, inbox::Fact::UpdateFailed)?;
                    self.persist("update_failed", Some(id))?;
                }
                return outcome;
            }
            "start" => {
                self.saved.attempts.remove(id);
                self.start(id)?;
            }
            "stop" => self.stop(id)?,
            "restart" => {
                self.validate_current()?;
                ensure!(
                    self.saved.desired.contains(id),
                    "restart requires desired service"
                );
                self.persist("restarting", Some(id))?;
                self.terminate(id)?;
                self.saved.attempts.remove(id);
                self.start_with_restart(id, true)?;
            }
            _ => bail!("unsupported action"),
        }
        self.status(id)
    }
    pub fn tick(&mut self) -> Result<()> {
        ensure!(!self.blocked, "lost custody");
        for id in self.order.clone() {
            if self.restart_doctor_holds(&id) {
                continue;
            }
            if let Some(r) = self.live.get_mut(&id) {
                let s = match r.process.status() {
                    Ok(s) => s,
                    Err(e) => {
                        self.blocked = true;
                        return Err(e.into());
                    }
                };
                let policy = &self.inventory.services[&id]["restartPolicy"];
                let monitoring = &self.inventory.services[&id]["monitoring"];
                if s.running {
                    if policy["enabled"] != true
                        || policy["onUnhealthy"] != true
                        || monitoring["enabled"] != true
                        || Instant::now() < r.probe_at
                    {
                        continue;
                    }
                    r.probe_at = Instant::now()
                        + Duration::from_secs(monitoring["intervalSeconds"].as_u64().unwrap_or(5));
                    if r.config.record_health(&mut r.http_history) {
                        r.failures = 0;
                        continue;
                    }
                    r.failures += 1;
                    if r.failures < monitoring["unhealthyThreshold"].as_u64().unwrap_or(1) {
                        continue;
                    }
                }
                let restart = policy["enabled"] == true
                    && (s.running || (s.exit_code != Some(0) && policy["onCrash"] != false));
                self.finish_process(
                    &id,
                    if s.running {
                        metrics::Termination::Stopped
                    } else if s.exit_code == Some(0) {
                        metrics::Termination::Exited
                    } else {
                        metrics::Termination::Crashed
                    },
                )?;
                if restart {
                    self.inbox_fact("health_unhealthy", &id, inbox::Fact::HealthUnhealthy)?;
                    self.history.monitor(
                        &id,
                        if s.running {
                            Reason::Unhealthy
                        } else {
                            Reason::Crashed
                        },
                    );
                    self.schedule(&id)?
                } else {
                    self.saved.suspended.insert(id.clone());
                    self.persist("exited", Some(&id))?;
                }
            } else if self
                .retry
                .get(&id)
                .is_some_and(|deadline| Instant::now() >= *deadline)
            {
                self.retry.remove(&id);
                self.failed_launches.insert(id.clone());
                self.validate_current()?;
                let dependencies = self.inventory.order(&id)?;
                if dependencies
                    .iter()
                    .any(|key| key != &id && !self.dependency_ready(key))
                    || self.launch_with_restart(&id, true).is_err()
                {
                    self.history.monitor(&id, Reason::RestartFailed);
                    self.schedule(&id)?;
                } else {
                    self.history.monitor(&id, Reason::Healthy);
                    self.inbox_fact("health_recovered", &id, inbox::Fact::HealthRecovered)?;
                    self.persist("generation_committed", None)?
                }
            }
        }
        Ok(())
    }
    fn schedule(&mut self, id: &str) -> Result<()> {
        let count = self.saved.attempts.entry(id.to_owned()).or_default();
        let policy = &self.inventory.services[id]["restartPolicy"];
        if u64::from(*count) >= policy["maxAttempts"].as_u64().unwrap_or(3) {
            self.saved.suspended.insert(id.into());
            self.history.monitor(id, Reason::MaxAttempts);
            return self.persist("retries_exhausted", Some(id));
        }
        let delay = Duration::from_secs(policy["backoffSeconds"].as_u64().unwrap_or(5));
        *count += 1;
        self.retry.insert(id.into(), Instant::now() + delay);
        self.persist("retry_pending", Some(id))
    }
}

// A stale PID is diagnostic data only. The durable lock marker is cleared
// by the old custodian after teardown. Never kill or adopt based on the PID.
fn reconcile(base: &Path, owners: &BTreeMap<String, u32>, create: bool) -> Result<()> {
    let run = if create {
        directory(base, "run")?
    } else {
        let path = base.join("run");
        plain(&path, true)?;
        path
    };
    for id in owners.keys() {
        part(id)?;
        plain(&run.join(id), true)?;
        plain(&run.join(id).join("custody.lock"), false)?;
    }
    let deadline = Instant::now() + Duration::from_secs(6);
    for e in fs::read_dir(run)? {
        let service = e?.path();
        plain(&service, true)?;
        for name in ["custody.lock", "action-custody.lock"] {
            let lock = service.join(name);
            match fs::symlink_metadata(&lock) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
                Ok(_) => plain(&lock, false)?,
            }
            let file = fs::OpenOptions::new().read(true).write(true).open(&lock)?;
            loop {
                match file.try_lock() {
                    Ok(()) => break,
                    Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => bail!("custody not released: {e}"),
                }
            }
            ensure!(
                file.metadata()?.len() == 0,
                "unconfirmed previous service tree teardown"
            );
        }
    }
    Ok(())
}
fn validate_policy(v: &V) -> Result<()> {
    validate_service_policy_inner(v, false)
}
fn validate_service_policy_with_doctor(v: &V) -> Result<()> {
    validate_service_policy_inner(v, true)
}
fn validate_service_policy_inner(v: &V, admitted_doctor: bool) -> Result<()> {
    terminal::validate(v)?;
    crate::provider::aliases(v)?;
    for field in [
        "broker",
        "isolation",
        "execconfig",
        "requires",
        "portmapping",
        "hooks",
        "doctor",
        "setup",
        "outputvarregex",
        "stdin",
        "healthcheck",
    ] {
        if field == "doctor" && admitted_doctor {
            continue;
        }
        ensure!(v.get(field).is_none(), "unsupported launch policy: {field}");
    }
    ensure!(
        v.get("enabled").is_none_or(|flag| flag == true),
        "invalid launch eligibility"
    );

    for (name, flags, fields) in [
        (
            "restartPolicy",
            &["enabled", "onCrash", "onUnhealthy"][..],
            &[("maxAttempts", 0), ("backoffSeconds", 0)][..],
        ),
        (
            "monitoring",
            &["enabled"][..],
            &[
                ("intervalSeconds", 1),
                ("unhealthyThreshold", 1),
                ("startupGraceSeconds", 0),
            ][..],
        ),
    ] {
        if let Some(p) = v.get(name) {
            ensure!(p.is_object(), "invalid policy");
            for flag in flags {
                ensure!(p.get(flag).is_none_or(V::is_boolean), "invalid policy flag")
            }
            for (key, min) in fields {
                if let Some(number) = p.get(key) {
                    ensure!(
                        number
                            .as_u64()
                            .is_some_and(|n| (*min..=u32::MAX as u64).contains(&n)),
                        "invalid policy limit"
                    )
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod service_base_tests {
    use super::*;

    #[test]
    fn existing_service_base_has_identical_encoded_paths_for_both_open_modes() {
        let root = tempfile::tempdir().unwrap();
        let sl = root.path().join(".service-lasso");
        fs::create_dir_all(sl.join("native-state").join("services")).unwrap();
        let ordinary = service_base(&sl, false).unwrap();
        let supervised = service_base(&sl, true).unwrap();
        assert_eq!(
            ordinary.as_os_str().as_encoded_bytes(),
            supervised.as_os_str().as_encoded_bytes()
        );
        for tail in ["run/demo/id", "run/demo/action-custody.lock"] {
            assert_eq!(
                ordinary.join(tail).as_os_str().as_encoded_bytes(),
                supervised.join(tail).as_os_str().as_encoded_bytes()
            );
        }
    }
}
