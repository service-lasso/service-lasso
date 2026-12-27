//! Single-writer supervisor actor. Service custody is independent of API client lifetime.
mod accounting;
mod doctor;
#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod generated_config;
mod hooks;
mod restart_doctor;
pub use restart_doctor::{
    RestartDoctorClaim, RestartDoctorResult, RestartDoctorRun, inspect_settled_doctors,
};
mod managed_update;
pub use doctor::{DoctorClaim, DoctorResult, DoctorRun};
pub use managed_update::ManagedUpdateOptions;
mod actions;
pub mod commands;
pub(crate) mod http_history;
mod service_reload;
pub use actions::{CommandInput, CommandOrigin, supported_run_permissions};
pub use control::{
    admit_prior_after_stop, instance_catalog_id, native_bound_retired, native_bound_stopped,
    native_quiescent,
};
mod control;
pub mod inbox;
mod inbox_review;
pub mod metrics;
mod orchestration;
mod prepared_checkout;
mod setup;
pub mod startup_budget;
pub use setup::SetupState;
mod direct;
pub mod terminal;

mod network;
mod releases;

pub mod broker_consumer;
mod broker_setup;
pub use broker_setup::BrokerProbe;

pub mod update_hooks;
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
pub use releases::{ReleaseAction, inspect_settled_updates};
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
pub use audit_history::{
    inspect_stopped_history, verified_stopped_actions, verify_complete_history,
};
mod broker_metadata;
mod editor;
mod login;
pub use login::LoginMethod;
mod metadata;
mod queue;
mod removal;
mod retention;
pub mod review_audit;
pub use editor::{RegistrationClaim, prepare_catalog};
pub use lasso_catalog::registration;
pub type RegistrationResult = lasso_catalog::Result<Vec<u8>>;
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
    #[serde(
        default,
        rename = "actionsEpoch",
        skip_serializing_if = "Option::is_none"
    )]
    actions_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queue: Option<queue::Queue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login_audit: Option<login::Journal>,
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
pub type ManagedBroker = (BrokerProbe, broker_consumer::BrokerConnector);
type AttachBroker<'a> = dyn FnMut(&mut Workspace) -> Result<ManagedBroker> + 'a;
/// Only a latched owner stop may unwind startup through normal shutdown.
/// Unrelated launch and rollback errors must still reach the caller.
#[derive(Debug)]
pub struct OwnerStopping(());
impl std::fmt::Display for OwnerStopping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("owner stopping")
    }
}
impl std::error::Error for OwnerStopping {}

/// Restricted view valid only for one probe turn. Check enrollment lazily
/// when a read is actually waiting, never from a cached setup snapshot.
pub struct ReadinessTurn<'a>(&'a Runtime);
impl ReadinessTurn<'_> {
    pub fn revision(&self) -> u64 {
        self.0.revision()
    }
    pub fn health_admitted(&self) -> bool {
        !self.0.broker_profile()
            || matches!(
                self.0.broker_setup_state(),
                Ok(lasso_state::BrokerSetupState::Initialized)
            )
    }
}

type OwnerPoll<'a> = &'a mut dyn FnMut(ReadinessTurn<'_>) -> Result<()>;

#[derive(Default)]
struct OwnerTurns<'a> {
    poll: Option<OwnerPoll<'a>>,
    budget: startup_budget::Budget,
}

pub struct Runtime {
    metrics: Option<metrics::MetricsLedger>,
    commands: commands::Journal,
    broker: Option<std::cell::RefCell<broker_consumer::BrokerConnector>>,
    broker_profile: bool,
    broker_probe: Option<BrokerProbe>,
    retention: retention::Retention,
    pub inventory: Inventory,
    workspace: Workspace,
    releases: BTreeMap<String, releases::Release>,
    release_snapshots: BTreeMap<String, releases::Snapshot>,
    managed_updates: BTreeMap<String, managed_update::Record>,
    restart_doctors: restart_doctor::Ledger,
    saved: Saved,
    history: History,
    revision: u64,
    live: BTreeMap<String, Running>,
    #[cfg(target_os = "linux")]
    closed_terminals: BTreeMap<String, terminal::Closed>,
    base: PathBuf,
    inbox: inbox::Source,
    workspace_root: PathBuf,
    physical_root: PathBuf,
    custodian: PathBuf,
    order: Vec<String>,
    failed_launches: BTreeSet<String>,
    retry: BTreeMap<String, Instant>,
    fresh_startup: bool,
    setup_task: Option<setup::SelectedSetup>,
    blocked: bool,
    observer: fn(&str),
    owner_stop: Option<std::sync::mpsc::Receiver<()>>,
    stopping: bool,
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
enum StartupBroker<'a> {
    Continuation(&'a lasso_state::HttpContinuation),
    Custody(&'a lasso_state::CommandCustody),
    Direct,
    Protected(Option<BrokerProbe>),
    Managed(&'a mut AttachBroker<'a>),
    Consumer(Box<broker_consumer::BrokerConnector>),
}
/// One opening attempt. The owner can register cancellation before reconciliation
/// without granting the journal admission callback mutable runtime access.
pub struct Opening<'a> {
    root: &'a Path,
    services: &'a Path,
    custodian: &'a Path,
    stop: Option<std::sync::mpsc::Receiver<()>>,
}
impl<'a> Opening<'a> {
    pub fn new(root: &'a Path, services: &'a Path, custodian: &'a Path) -> Self {
        Self {
            root,
            services,
            custodian,
            stop: None,
        }
    }
    pub fn with_stop(mut self, stop: std::sync::mpsc::Receiver<()>) -> Self {
        self.stop = Some(stop);
        self
    }
    pub fn broker<T>(
        self,
        probe: Option<BrokerProbe>,
        admit: impl FnOnce(&Runtime) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Runtime, T)> {
        Runtime::open_profile(self, false, StartupBroker::Protected(probe), admit)
    }
    pub fn continuation<T>(
        self,
        proof: &lasso_state::HttpContinuation,
        admit: impl FnOnce(&Runtime) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Runtime, T)> {
        Runtime::open_profile(self, false, StartupBroker::Continuation(proof), admit)
    }
    pub fn direct<T>(
        self,
        writable: bool,
        admit: impl FnOnce(&Runtime) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Runtime, T)> {
        Runtime::open_profile(self, writable, StartupBroker::Direct, admit)
    }
    pub fn custody<T>(
        self,
        writable: bool,
        custody: &lasso_state::CommandCustody,
        admit: impl FnOnce(&Runtime) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Runtime, T)> {
        custody.admitted(self.root)?;
        Runtime::open_profile(self, writable, StartupBroker::Custody(custody), admit)
    }
    pub fn managed<T>(
        self,
        mut attach: impl FnMut(&mut Workspace) -> Result<ManagedBroker>,
        admit: impl FnOnce(&Runtime) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Runtime, T)> {
        Runtime::open_profile(self, false, StartupBroker::Managed(&mut attach), admit)
    }
}
impl Runtime {
    pub fn open(root: &Path, services: &Path, custodian: &Path) -> Result<Self> {
        Self::open_checked(root, services, custodian, false, |_| {
            Ok(((), Default::default()))
        })
        .map(|(runtime, _)| runtime)
    }
    pub fn open_writable(root: &Path, services: &Path, custodian: &Path) -> Result<Self> {
        Self::open_checked(root, services, custodian, true, |_| {
            Ok(((), Default::default()))
        })
        .map(|(runtime, _)| runtime)
    }
    pub fn open_broker(
        root: &Path,
        services: &Path,
        custodian: &Path,
        probe: Option<BrokerProbe>,
    ) -> Result<Self> {
        Self::open_broker_checked(root, services, custodian, probe, |_| {
            Ok(((), Default::default()))
        })
        .map(|(rt, _)| rt)
    }
    pub fn open_broker_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        probe: Option<BrokerProbe>,
        admit: impl FnOnce(&Self) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Self, T)> {
        Opening::new(root, services, custodian).broker(probe, admit)
    }
    pub fn open_continuation_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        proof: &lasso_state::HttpContinuation,
        admit: impl FnOnce(&Self) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Self, T)> {
        Opening::new(root, services, custodian).continuation(proof, admit)
    }
    pub fn open_custody(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        custody: &lasso_state::CommandCustody,
    ) -> Result<Self> {
        Self::open_custody_checked(root, services, custodian, writable, custody, |_| {
            Ok(((), Default::default()))
        })
        .map(|(runtime, _)| runtime)
    }
    /// Validate linked readers under the runtime lease before reconciliation.
    pub fn open_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        admit: impl FnOnce(&Self) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Self, T)> {
        Opening::new(root, services, custodian).direct(writable, admit)
    }
    /// Admit the exact parent-held command lock and validate linked readers.
    pub fn open_custody_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        writable: bool,
        custody: &lasso_state::CommandCustody,
        admit: impl FnOnce(&Self) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Self, T)> {
        Opening::new(root, services, custodian).custody(writable, custody, admit)
    }
    pub fn open_managed_checked<T>(
        root: &Path,
        services: &Path,
        custodian: &Path,
        attach: impl FnMut(&mut Workspace) -> Result<ManagedBroker>,
        admit: impl FnOnce(&Self) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Self, T)> {
        Opening::new(root, services, custodian).managed(attach, admit)
    }
    /// Acquire and validate linked journal readers under the native lease
    /// before any desired service is recovered. The caller keeps their leases.
    fn open_profile<T>(
        opening: Opening<'_>,
        writable: bool,
        broker_source: StartupBroker<'_>,
        admit: impl FnOnce(&Self) -> Result<(T, commands::Coverage)>,
    ) -> Result<(Self, T)> {
        let Opening {
            root,
            services,
            custodian,
            stop,
        } = opening;
        let continuation = if let StartupBroker::Continuation(proof) = &broker_source {
            Some(*proof)
        } else {
            None
        };
        let custody = if let StartupBroker::Custody(c) = &broker_source {
            Some(*c)
        } else {
            None
        };
        let (mut profile, attach, mut connector) = match broker_source {
            StartupBroker::Direct | StartupBroker::Custody(_) | StartupBroker::Continuation(_) => {
                (None, None, None)
            }
            StartupBroker::Protected(probe) => (Some(probe), None, None),
            StartupBroker::Managed(f) => (Some(None), Some(f), None),
            StartupBroker::Consumer(c) => (Some(None), None, Some(*c)),
        };
        let broker_profile = profile.is_some();
        ensure!(
            root.is_absolute() && services.is_absolute() && custodian.is_absolute(),
            "explicit absolute paths required"
        );
        let mut editor = if writable {
            Some(editor::Editor::open(root, services)?)
        } else {
            editor::Editor::immutable(services)?;
            None
        };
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
        let mut workspace = if let Some(probe) = &mut profile {
            let mut ws = lasso_state::open_generated_broker_workspace(root)?;
            match ws.broker_setup_state()? {
                lasso_state::BrokerSetupState::Fresh => {
                    ensure!(
                        connector.is_none() && probe.is_none(),
                        "unexpected Broker probe"
                    )
                }
                lasso_state::BrokerSetupState::Initialized => {
                    if let Some(attach) = attach {
                        let (status, owner) = attach(&mut ws)?;
                        *probe = Some(status);
                        connector = Some(owner);
                    }
                    if let Some(owner) = connector.as_mut() {
                        owner.bind(&ws, root, custodian)?;
                    }
                    if connector.is_none() || probe.is_some() {
                        probe
                            .as_ref()
                            .context("missing Broker probe")?
                            .verify(&ws)?;
                    }
                }
            }
            ws
        } else {
            let ws = match continuation {
                Some(proof) => proof.acquire(root, services)?,
                None => Workspace::open(root)?,
            };
            ensure!(
                ws.read("broker-enrollment")?.is_none(),
                "generated workspace requires explicit Broker profile"
            );
            ws
        };
        if let Some(custody) = custody {
            custody.admitted(root)?;
        }
        control::validate(&workspace)?;
        lasso_state::read_native_instance(root)?;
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
        let base = directory(&sl.join("native-state"), "services")?;
        reconcile(&base, &saved.owners)?;
        for key in saved.data_paths.values() {
            part(key)?;
        }
        let mut inbox = inbox::Source::open(&workspace)?;
        if saved.inbox_epoch.as_deref() != Some(inbox::EPOCH) {
            if !had_lifecycle && inbox.pristine() {
                saved.inbox_epoch = Some(inbox::EPOCH.into());
            } else {
                inbox = inbox::Source::load(None);
            }
        }
        let commands = commands::Journal::open(&workspace, &saved)?;
        let mut runtime = Self {
            metrics: accounting::restore(&workspace, &saved)?,
            commands,
            broker_profile,
            broker: connector.map(std::cell::RefCell::new),
            broker_probe: profile.flatten(),
            editor,
            retention,
            releases: BTreeMap::new(),
            release_snapshots: releases::load_snapshots(&workspace)?,
            managed_updates: managed_update::load(&workspace)?,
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
            #[cfg(target_os = "linux")]
            closed_terminals: BTreeMap::new(),
            failed_launches: BTreeSet::new(),
            retry: BTreeMap::new(),
            setup_task: None,
            blocked: false,
            observer: |_| {},
            owner_stop: stop,
            stopping: false,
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
        let (readers, coverage) = admit(&runtime)?;
        runtime.verify_coverage(&coverage)?;
        if let Some(custody) = custody {
            custody.admitted(root)?;
        }
        if let Some(proof) = continuation {
            proof.recheck(&runtime.workspace, services)?;
        }
        let unresolved_restart = runtime.recover_restart_doctors()?;
        let unresolved_doctor = runtime.recover_doctors()?;
        if unresolved_restart {
            runtime.blocked = true;
            bail!("restart Doctor recovery remains unresolved");
        }
        runtime.recover_commands()?;
        runtime.recover_managed_updates();
        runtime.reconcile_releases()?;
        runtime.saved.owners.clear();
        runtime.audit_projection()?;
        if broker_profile && runtime.broker_pristine() {
            return Ok((runtime, readers));
        }
        runtime.persist("preflight_reconciliation", None)?;
        let desired = runtime.saved.desired.clone();
        for id in desired.into_iter().filter(|_| !unresolved_doctor) {
            if runtime.owner_stopping() {
                break;
            }
            if runtime
                .inventory
                .order(&id)?
                .iter()
                .any(|k| runtime.saved.suspended.contains(k))
            {
                continue;
            }
            if let Err(error) = runtime.start(&id) {
                if error.is::<OwnerStopping>() && runtime.owner_stopping() {
                    break;
                }
                return Err(error);
            }
        }
        runtime.persist("generation_committed", None)?;
        if unresolved_doctor {
            runtime.blocked = true;
        }
        Ok((runtime, readers))
    }
    /// Only the actor that owns this runtime can install its stop receiver.
    pub fn watch_owner_stop(&mut self, stop: std::sync::mpsc::Receiver<()>) -> Result<()> {
        ensure!(self.owner_stop.is_none(), "owner already attached");
        self.owner_stop = Some(stop);
        Ok(())
    }

    /// Keep a stop observed by a nested readiness turn visible to actor teardown.
    pub fn owner_stopping(&mut self) -> bool {
        if !self.stopping
            && self
                .owner_stop
                .as_ref()
                .is_some_and(|rx| rx.try_recv().is_ok())
        {
            self.stopping = true;
        }
        self.stopping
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
    // A lost peer cannot authorize a new intent. It also cannot prevent
    // the owner recording what happened to an already admitted child.
    fn only_settles_operations(&self, value: &V) -> Result<bool> {
        let Some(V::Object(old)) = self.operations()? else {
            return Ok(false);
        };
        let Some(next) = value.as_object() else {
            return Ok(false);
        };
        Ok(old.len() == next.len()
            && old.iter().all(|(key, prior)| {
                let Some(row) = next.get(key) else {
                    return false;
                };
                if prior == row {
                    return true;
                }
                let op = &row["operation"];
                if !matches!(
                    prior["operation"]["status"].as_str(),
                    Some("running" | "queued")
                ) || !matches!(
                    op["status"].as_str(),
                    Some("succeeded" | "failed" | "cancelled" | "unknown_after_crash")
                ) || op["outcome"] != op["status"]
                    || op["cancellationSupported"] != false
                {
                    return false;
                }
                let mut expected = prior.clone();
                for field in [
                    "phase",
                    "updatedAt",
                    "outcome",
                    "status",
                    "cancellationSupported",
                ] {
                    expected["operation"][field] = op[field].clone();
                }
                if row.get("flags").is_some() && op["status"] == "succeeded" {
                    expected["flags"] = row["flags"].clone();
                }
                &expected == row
            }))
    }
    pub fn commit_operations(&mut self, expected: u64, value: V) -> Result<()> {
        if self.broker_profile && !self.only_settles_operations(&value)? {
            self.broker_effect_allowed()?;
        }
        ensure!(
            !self.blocked && expected == self.revision,
            "stale operator generation"
        );
        ensure!(self.operations_fit(&value, 0)?, "invalid operation state");
        let mut changes = vec![Change::put("operator-operations-v1", value)];
        if self.metrics_pristine() {
            self.admit_metrics()?;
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
        let (counts, details) = self.inbox.records()?;
        if let Some(value) = details {
            changes.push(Change::put(inbox::DETAILS, value));
        }
        if let Some(value) = counts {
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
        if !self.managed_updates.is_empty() || self.workspace.read(managed_update::KEY)?.is_some() {
            changes.push(Change::put(
                managed_update::KEY,
                serde_json::to_value(&self.managed_updates)?,
            ));
        }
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
        catalog(catalog(Installer::new(&cache))?.acquire(&selection, true, offline))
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
        let mut manifest = self.broker_public_manifest(id)?;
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
    /// Select only the declared local provider. A missing native file
    /// never causes a fallback to older catalog material.
    pub fn certificate_provider(&self) -> Result<PathBuf> {
        const ID: &str = "@localcert";
        ensure!(
            !self.blocked
                && self.inventory.services.contains_key(ID)
                && self.workspace.generation()? == self.revision,
            "provider unavailable"
        );
        self.validate_current()?;
        Ok(if self.saved.data_paths.contains_key(ID) {
            self.run_path(ID)
        } else {
            self.inventory.root.join(ID)
        })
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
                && (
                    self.workspace.read(inbox::KEY)?,
                    self.workspace.read(inbox::DETAILS)?
                ) == self.inbox.records()?,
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
        let mut proposed = inbox::Source::load(self.inbox.document()?);
        if proposed.transition(id, action)? {
            ensure!(proposed.available(), "Inbox capacity unavailable");
            self.admit_metrics()?;
            self.inbox = proposed;
            self.persist("inbox_transition", None)?;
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
        let mut proposed = inbox::Source::load(self.inbox.document()?);
        if proposed.record(&identity, fact)? {
            ensure!(proposed.available(), "Inbox capacity unavailable");
            self.admit_metrics()?;
            self.inbox = proposed;
            self.persist("inbox_observed", None)?;
        }
        ensure!(self.inbox.available(), "Inbox capacity unavailable");
        Ok(())
    }
    fn inbox_fact(&mut self, domain: &str, id: &str, fact: inbox::Fact) -> Result<()> {
        use sha2::{Digest, Sha256};
        let identity = format!(
            "{:x}",
            Sha256::digest(format!("native-inbox:{domain}:{id}:{}", self.revision).as_bytes())
        );
        self.inbox.record_for(&identity, fact, Some(id))?;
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
    pub fn observed_update(&self, id: &str) -> Option<V> {
        self.history.observed_update(id)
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
                let builder = &mut tempfile::Builder::new();
                #[cfg(unix)]
                if id == "@localcert" {
                    use std::os::unix::fs::PermissionsExt;
                    builder.permissions(fs::Permissions::from_mode(0o700));
                }
                let stage = builder.tempdir_in(&service)?;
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
            self.doctor_binding(id)?;
            validate_service_policy_with_doctor(&self.inventory.services[id])?;
        } else {
            validate_service_policy(&self.inventory.services[id])?;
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
    fn launch(&mut self, id: &str, restart: bool) -> Result<()> {
        self.launch_with_turn(id, restart, &mut OwnerTurns::default())
    }
    fn launch_with_turn(
        &mut self,
        id: &str,
        restart: bool,
        turn: &mut OwnerTurns<'_>,
    ) -> Result<()> {
        self.broker_effect_allowed()?;
        let outcome = self.try_launch_with_turn(id, restart, false, None, turn);
        if outcome.is_err() {
            self.failed_launches.insert(id.to_owned());
        } else {
            self.failed_launches.remove(id);
        }
        outcome
    }
    fn try_launch(&mut self, id: &str, restart: bool, prepared: bool) -> Result<()> {
        self.try_launch_with_doctor(id, restart, prepared, None)
    }
    fn try_launch_with_doctor(
        &mut self,
        id: &str,
        restart: bool,
        prepared: bool,
        admission: Option<&restart_doctor::LaunchAdmission<'_>>,
    ) -> Result<()> {
        self.try_launch_with_turn(id, restart, prepared, admission, &mut OwnerTurns::default())
    }
    fn try_launch_with_turn(
        &mut self,
        id: &str,
        restart: bool,
        prepared: bool,
        admission: Option<&restart_doctor::LaunchAdmission<'_>>,
        turn: &mut OwnerTurns<'_>,
    ) -> Result<()> {
        ensure!(!self.owner_stopping(), OwnerStopping(()));
        ensure!(
            !prepared || admission.is_none(),
            "prepared Doctor admission prohibited"
        );
        if self.running(id) {
            return Ok(());
        }
        self.persist("preflight_reconciliation", Some(id))?;
        let mut cfg = self.config_for_ports(id, None)?;
        if let Some(admission) = admission {
            self.verify_restart_launch(id, admission, None)?;
            validate_service_policy_with_doctor(&self.inventory.services[id])?;
        } else {
            validate_service_policy(&self.inventory.services[id])?;
        }
        let datagrams = cfg.reserve_udp()?;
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
        let cwd = if prepared {
            self.verify_run(id, &cfg)?;
            self.run_path(id)
        } else {
            self.materialize(id, &cfg)?
        };
        let service = self.base.join("run").join(id);
        let spec = LaunchSpec {
            program,
            args,
            cwd,
            env: self.broker_environment(id, &cfg.env)?,
            ports: cfg.ports.clone(),
            health: None,
            log_capacity: 16384,
            startup_timeout_ms: 5000,
            lease_path: Some(service.join("custody.lock")),
        };
        let tracked = if let Some(m) = &mut self.metrics {
            m.reserve_launch(id, restart).is_ok()
        } else {
            false
        };
        self.persist("configuration_materialized", Some(id))?;
        if let Some(admission) = admission {
            self.verify_restart_launch(id, admission, Some(&cfg))?;
        }
        drop(datagrams);
        drop(held);
        let started = Instant::now();
        #[cfg(target_os = "linux")]
        self.closed_terminals.remove(id);
        let mut process = match terminal::Process::start(
            &self.custodian,
            spec,
            &self.inventory.services[id],
            &self.inventory.root.join(id),
        ) {
            Ok(p) => p,
            Err(e) => {
                if tracked {
                    self.metrics
                        .as_mut()
                        .unwrap()
                        .launch_failed(id, metrics::LaunchFailure::Uncertain)?;
                }
                return Err(e);
            }
        };
        self.persist("process_spawned", Some(id))?;
        let pid = process.status()?.pid;
        self.saved.owners.insert(id.into(), pid);
        if tracked {
            self.metrics
                .as_mut()
                .unwrap()
                .launched(id, pid, &accounting::now())?;
        }
        self.persist("ownership_persisted", Some(id))?;
        if let Err(e) = cfg.wait_owned(&mut turn.budget, || {
            ensure!(!self.owner_stopping(), OwnerStopping(()));
            if !process.status()?.running {
                return Ok(false);
            }
            if let Some(poll) = &mut turn.poll {
                poll(ReadinessTurn(self))?;
            }
            ensure!(!self.owner_stopping(), OwnerStopping(()));
            Ok(process.status()?.running)
        }) {
            // This process has not entered live yet. A destructor cannot
            // establish successful cancellation for the gateway owner.
            if e.is::<OwnerStopping>()
                && !matches!(process.stop_snapshot(), Ok(final_state)
                    if final_state.state.pid == pid && !final_state.state.running)
            {
                // Keep the persisted owner for reconciliation. No rollback
                // or normal shutdown may clear uncertain teardown evidence.
                self.blocked = true;
                anyhow::bail!("interrupted startup teardown unconfirmed");
            }
            if tracked {
                self.metrics
                    .as_mut()
                    .unwrap()
                    .mark_service_unavailable(id, metrics::Fault::UncertainLaunch)?;
            }
            return Err(e);
        }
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
        self.start_with_turn(id, &mut OwnerTurns::default())
    }
    fn start_with_turn(&mut self, id: &str, turn: &mut OwnerTurns<'_>) -> Result<()> {
        let outcome = self.start_plan(id, false, turn);
        if outcome.is_err() {
            self.failed_launches.insert(id.to_owned());
        } else {
            self.failed_launches.remove(id);
        }
        outcome
    }
    fn preflight_start(&self, id: &str) -> Result<Vec<String>> {
        self.validate_current()?;
        let plan = self.inventory.order(id)?;
        // Check every target before any dependency gets a process or files.
        for key in &plan {
            validate_service_policy(&self.inventory.services[key])?;
            self.config_for_run(key)?;
            self.command(key)?;
        }
        self.broker_preflight(&plan)?;
        Ok(plan)
    }
    fn start_plan(&mut self, id: &str, restart: bool, turn: &mut OwnerTurns<'_>) -> Result<()> {
        let plan = self.preflight_start(id)?;
        let mut started = Vec::<String>::new();
        for key in plan {
            if self.inventory.services[&key]["role"] == "provider" {
                continue;
            }
            if self.running(&key) {
                continue;
            }
            if let Err(failure) = self.launch_with_turn(&key, restart && key == id, turn) {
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
        #[cfg(target_os = "linux")]
        self.closed_terminals.clear();
        let result = self.shutdown_inner();
        #[cfg(target_os = "linux")]
        self.closed_terminals.clear();
        result
    }
    fn shutdown_inner(&mut self) -> Result<()> {
        let setup_settled = self.drain_setup();
        let cleanup = self.stop_commands();
        if self.broker_profile && self.live.is_empty() && self.workspace.read(KEY)?.is_none() {
            cleanup?;
            setup_settled?;
            return Ok(());
        }
        self.saved.desired.clear();
        self.persist("stopping", None)?;
        for key in self.order.clone().into_iter().rev() {
            self.terminate(&key)?;
        }
        cleanup?;
        setup_settled?;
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
    /// Collect normal lifecycle and optional numeric facts from the same probe.
    /// Only the guarded diagnostics adapter consumes the side channel.
    pub fn diagnostic_list(&mut self) -> Result<Vec<DiagnosticStatus>> {
        self.order
            .clone()
            .into_iter()
            .map(|id| {
                let mut http = None;
                let lifecycle = self.status_observed(&id, &mut http)?;
                Ok(DiagnosticStatus { lifecycle, http })
            })
            .collect()
    }
    fn status(&mut self, id: &str) -> Result<V> {
        self.status_observed(id, &mut None)
    }
    fn status_observed(&mut self, id: &str, observed: &mut Option<(u16, u16)>) -> Result<V> {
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
            json!({"serviceId":id,"installed":installed,"configured":configured,"restartCount":restarts,"uptimeMs":r.since.elapsed().as_millis() as u64,"running":s.running,"pid":s.pid,"healthy":s.running && r.config.observe_health(observed, Some(&mut r.http_history)),"exitCode":s.exit_code}),
        )
    }
    /// Reserve a request before process effects. A lost response never grants
    /// permission to repeat an ambiguous effect after recovery.
    pub fn execute_once(&mut self, request: Request, key: &str) -> Result<V> {
        self.dispatch_owned(request, Some(key), &mut OwnerTurns::default())
    }
    /// Yield a restricted view of owner state between launch probes. A failed turn
    /// aborts the launch through the existing rollback and receipt path.
    pub fn dispatch_interactive(
        &mut self,
        request: Request,
        key: Option<&str>,
        turn: &mut dyn FnMut(ReadinessTurn<'_>) -> Result<()>,
    ) -> Result<V> {
        let mut owner = OwnerTurns {
            poll: Some(turn),
            budget: startup_budget::Budget::interactive(),
        };
        self.dispatch_owned(request, key, &mut owner)
    }
    fn dispatch_owned(
        &mut self,
        mut request: Request,
        key: Option<&str>,
        turn: &mut OwnerTurns<'_>,
    ) -> Result<V> {
        let Some(key) = key else {
            return self.dispatch_with_turn(request, turn);
        };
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
        let result = self.dispatch_with_turn(request, turn);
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
        self.record_effect_state(id, action, key, ok)
    }
    fn record_effect_state(&mut self, id: &str, action: &str, key: &str, ok: bool) -> Result<()> {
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
        self.record_observation(id, action, key, ok, None)
    }
    // Settlement records already observed outcomes and grants no new effect.
    fn record_observation(
        &mut self,
        id: &str,
        action: &str,
        key: &str,
        ok: bool,
        metadata: Option<V>,
    ) -> Result<()> {
        let mut row = json!({"at":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"serviceId":id,"action":action,"key":key,"ok":ok,"revision":self.revision});
        if let Some(value) = metadata {
            row["metadata"] = value;
        }
        if let Err(error) = self.saved.history.append(&self.workspace, &row) {
            self.blocked = true;
            return Err(error);
        }
        if action == "restart" {
            self.history.restart(id, ok);
        }
        if !ok && !matches!(action, "update" | "service.stdin.write") {
            // The immutable accepted effect identity makes replay a no-op.
            use sha2::{Digest, Sha256};
            let identity = format!(
                "{:x}",
                Sha256::digest(format!("native-inbox:failed-effect:{key}").as_bytes())
            );
            self.inbox
                .record_for(&identity, inbox::Fact::LifecycleFailed, Some(id))?;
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
        self.dispatch_with_turn(request, &mut OwnerTurns::default())
    }
    fn dispatch_with_turn(&mut self, request: Request, turn: &mut OwnerTurns<'_>) -> Result<V> {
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
                self.start_with_turn(id, turn)?;
            }
            "stop" => self.stop(id)?,
            "restart" => {
                self.validate_current()?;
                ensure!(
                    self.saved.desired.contains(id),
                    "restart requires desired service"
                );
                // Validate the target and dependencies before disturbing a live
                // owner. start_plan rechecks after termination before relaunch.
                self.preflight_start(id)?;
                self.persist("restarting", Some(id))?;
                self.terminate(id)?;
                self.saved.attempts.remove(id);
                self.start_plan(id, true, turn)?;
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
                    if r.config
                        .observe_health(&mut None, Some(&mut r.http_history))
                    {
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
                    || self.launch(&id, true).is_err()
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
fn reconcile(base: &Path, owners: &BTreeMap<String, u32>) -> Result<()> {
    let run = directory(base, "run")?;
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
    ensure!(
        v.get("broker").is_none(),
        "unsupported Broker action policy"
    );
    validate_service_policy(v)
}
fn validate_service_policy(v: &V) -> Result<()> {
    validate_service_policy_inner(v, false)
}
fn validate_service_policy_with_doctor(v: &V) -> Result<()> {
    validate_service_policy_inner(v, true)
}
fn validate_service_policy_inner(v: &V, admitted_doctor: bool) -> Result<()> {
    terminal::validate(v)?;
    direct::validate(v)?;
    crate::provider::aliases(v)?;
    broker_consumer::validate(v)?;
    if let Some(policy) = v.get("isolation") {
        ensure!(
            crate::isolation::status(policy)?["startBlocked"] == false,
            "required isolation unavailable"
        );
    }
    for field in [
        "execconfig",
        "requires",
        "portmapping",
        "hooks",
        "doctor",
        "setup",
        "outputvarregex",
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

/// Inspect a committed snapshot only. Never grant activation or infer
/// an enrollment from a missing ledger. Returned bits identify observed data.
pub fn inspect_stopped_accounting(snapshot: &lasso_state::Snapshot) -> Result<(bool, bool)> {
    let docs = &snapshot.documents;
    let raw = docs.get(KEY).context("missing lifecycle")?;
    let saved: Saved = serde_json::from_value(raw.clone())?;
    ensure!(
        saved.phase == "stopped"
            && saved.pending.is_none()
            && saved.owners.is_empty()
            && saved.desired.is_empty(),
        "unsettled lifecycle"
    );
    ensure!(
        saved.queue.as_ref().is_none_or(queue::Queue::valid)
            && raw.get("queue").is_none_or(V::is_object),
        "invalid queue"
    );
    if let Some(journal) = &saved.login_audit {
        journal.validate()?;
    }
    let present = match (saved.metrics_epoch.as_deref(), docs.get(metrics::KEY)) {
        (Some(epoch), Some(value)) => {
            let ledger = metrics::MetricsLedger::decode(value.clone())?;
            ensure!(
                ledger.epoch() == epoch && ledger.settled(&saved.launches),
                "unsettled accounting"
            );
            true
        }
        (None, None)
            if !docs.contains_key("broker-enrollment") && raw.get("metricsEpoch").is_none() =>
        {
            false
        }
        _ => anyhow::bail!("missing accounting link"),
    };
    Ok((present, saved.queue.is_some()))
}

/// Never serialize probe evidence as part of ordinary lifecycle state.
pub struct DiagnosticStatus {
    pub lifecycle: V,
    pub http: Option<(u16, u16)>,
}
