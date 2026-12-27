//! One-file generated exchange and explicit retained-owner inverse. No Runtime adapter.
use super::*;
use std::{net::SocketAddr, os::fd::AsRawFd};
pub(in crate::runtime::generated_config) mod trial;
const DOCUMENT: &str = "generated-config-exchange-v1";
const MARKER: &str = "generated_config_exchange_epoch";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::runtime::generated_config) struct Claim {
    operation: String,
    actor: String,
    workspace: String,
    generation: u64,
    service: String,
    catalog: String,
    definition: String,
    prior: String,
    expires_at: String,
    expected: Vec<SocketAddr>,
}
impl Claim {
    pub(in crate::runtime::generated_config) fn issue(
        owner: &mut writer::Committed,
        operation: String,
        actor: String,
        expected: Vec<SocketAddr>,
        expires_at: String,
    ) -> Result<Self> {
        owner.verify()?;
        let prior = &owner.record;
        let claim = Self {
            operation,
            actor,
            workspace: owner.runtime.workspace.native_workspace_id()?,
            generation: owner.runtime.workspace.generation()?,
            service: prior.claim.service.clone(),
            catalog: prior.claim.catalog.clone(),
            definition: prior.claim.definition.clone(),
            prior: digest(prior)?,
            expires_at,
            expected,
        };
        ensure!(claim.valid(), "invalid exchange claim");
        Ok(claim)
    }
    fn valid(&self) -> bool {
        self.operation
            .strip_prefix("generated-config-exchange-operation-")
            .is_some_and(|id| {
                id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            && [
                &self.actor,
                &self.workspace,
                &self.catalog,
                &self.definition,
                &self.prior,
            ]
            .into_iter()
            .all(|s| hex(s))
            && part(&self.service).is_ok()
            && self.generation.checked_add(5).is_some()
            && self.expires_at.len() == 24
            && chrono::DateTime::parse_from_rfc3339(&self.expires_at).is_ok()
            && !self.expected.is_empty()
            && self.expected.len() <= 256
            && self
                .expected
                .iter()
                .all(|a| a.ip() == std::net::Ipv4Addr::LOCALHOST && a.port() > 0)
            && self.expected.iter().collect::<BTreeSet<_>>().len() == self.expected.len()
    }
    fn current(&self) -> bool {
        chrono::DateTime::parse_from_rfc3339(&self.expires_at)
            .is_ok_and(|at| at.with_timezone(&Utc) > Utc::now())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Generation {
    name: String,
    parent: stage::Identity,
    root: stage::Identity,
    directories: Vec<stage::DirectoryFact>,
    files: Vec<stage::FileFact>,
}
type Witness = stage::SwapWitness;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u8,
    claim: Claim,
    phase: String,
    candidate: Generation,
    changed: String,
    binding: String,
    witness: Option<Witness>,
    current_binding: Option<String>,
    accepted_generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recorded_generation: Option<u64>,
    capacity: String,
}
impl Intent {
    fn commitment(&self) -> Result<String> {
        digest(&(
            "generated-config-exchange-intent-v1",
            &self.claim,
            &self.candidate,
            &self.changed,
        ))
    }
    fn future(&self, prior: &Record) -> Result<Value> {
        let old = prior
            .files
            .iter()
            .find(|f| f.path == self.changed)
            .context("prior exchange file missing")?;
        let new = self
            .candidate
            .files
            .iter()
            .find(|f| f.path == self.changed)
            .context("candidate exchange file missing")?;
        let mut value = serde_json::to_value(self)?;
        value["capacity"] = json!("");
        value["phase"] = json!("unknown_after_crash");
        value["current_binding"] = json!("f".repeat(64));
        value["accepted_generation"] = json!(u64::MAX);
        if self.recorded_generation.is_some() {
            value["recorded_generation"] = json!(u64::MAX);
        }
        value["witness"] = serde_json::to_value(Witness {
            current: new.clone(),
            backup: old.clone(),
        })?;
        for role in ["current", "backup"] {
            value["witness"][role]["changed"] = json!([i64::MIN, 999_999_999]);
        }
        Ok(value)
    }
    fn reserve(&mut self, prior: &Record) -> Result<()> {
        self.capacity.clear();
        let size = serde_json::to_vec(&self.future(prior)?)?
            .len()
            .checked_add(512)
            .context("exchange capacity overflow")?
            .div_ceil(1024)
            * 1024;
        ensure!(size <= LIMIT, "exchange document capacity");
        let current = serde_json::to_vec(self)?.len();
        ensure!(current <= size, "exchange document capacity");
        self.capacity = "x".repeat(size - current);
        Ok(())
    }
    fn frames(&self, prior: &Record) -> Result<(Record, Record)> {
        ensure!(
            self.phase != "unknown_after_crash",
            "exchange outcome uncertain"
        );
        let mut current = prior.clone();
        let mut backup = prior.clone();
        backup.root = self.candidate.root.clone();
        backup.directories = Some(self.candidate.directories.clone());
        backup.files = self.candidate.files.clone();
        backup.selection = Some(self.claim.expected.clone());
        if let Some(w) = &self.witness {
            *current
                .files
                .iter_mut()
                .find(|f| f.path == self.changed)
                .context("current exchange file missing")? = w.current.clone();
            *backup
                .files
                .iter_mut()
                .find(|f| f.path == self.changed)
                .context("backup exchange file missing")? = w.backup.clone();
            if self.phase != "rolled_back" {
                current.selection = Some(self.claim.expected.clone());
            }
        }
        for frame in [&mut current, &mut backup] {
            frame.binding = frame.commitment()?;
            frame.reserve()?;
            frame.valid()?;
        }
        Ok((current, backup))
    }
    fn current_receipt(&self, prior: &Record) -> Result<Record> {
        Ok(self.frames(prior)?.0)
    }
    fn valid(&self, prior: &Record) -> Result<()> {
        prior.valid()?;
        ensure!(
            self.version == 1
                && self.claim.valid()
                && self.claim.prior == digest(prior)?
                && prior.version == 3
                && prior.phase == Phase::Committed,
            "unsupported exchange intent"
        );
        ensure!(
            self.claim.workspace == prior.claim.workspace
                && self.claim.service == prior.claim.service
                && self.claim.catalog == prior.claim.catalog
                && self.claim.definition == prior.claim.definition
                && self.claim.generation
                    >= prior
                        .accepted_generation
                        .context("uncommitted prior receipt")?,
            "foreign exchange source"
        );
        ensure!(
            self.candidate
                .name
                .strip_prefix("generated-stage-")
                .is_some_and(|s| s.len() == 32
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
                && self.candidate.parent == prior.parent
                && self.candidate.root != prior.root
                && self.candidate.root.valid(),
            "foreign candidate generation"
        );
        // Reuse the original closed record checker for all candidate tree bounds.
        let mut candidate = prior.clone();
        candidate.root = self.candidate.root.clone();
        candidate.directories = Some(self.candidate.directories.clone());
        candidate.files = self.candidate.files.clone();
        candidate.selection = Some(self.claim.expected.clone());
        candidate.binding = candidate.commitment()?;
        candidate.reserve()?;
        candidate.valid()?;
        ensure!(
            prior
                .files
                .iter()
                .map(|f| &f.path)
                .eq(self.candidate.files.iter().map(|f| &f.path)),
            "generated path set changed"
        );
        ensure!(
            prior
                .files
                .iter()
                .all(|f| !matches!(f.path.split('/').next(), Some("data" | ".state"))),
            "protected generated path"
        );
        let changed = prior
            .files
            .iter()
            .zip(&self.candidate.files)
            .filter(|(a, b)| a.size != b.size || a.sha256 != b.sha256)
            .map(|(a, _)| a.path.as_str())
            .collect::<Vec<_>>();
        ensure!(
            changed == [self.changed.as_str()]
                && prior.selection.as_ref() != Some(&self.claim.expected),
            "exactly one changed endpoint file required"
        );
        let base = self.claim.generation;
        let generation = self.recorded_generation.unwrap_or(base + 1);
        let old = prior
            .files
            .iter()
            .find(|f| f.path == self.changed)
            .context("original changed file missing")?;
        let new = self
            .candidate
            .files
            .iter()
            .find(|f| f.path == self.changed)
            .context("candidate changed file missing")?;
        if let Some(w) = &self.witness {
            let forward = w.current.same_original(new) && w.backup.same_original(old);
            let reverse = w.current.same_original(old) && w.backup.same_original(new);
            ensure!(
                if self.phase == "rolled_back" {
                    reverse
                } else if self.phase == "unknown_after_crash" {
                    forward || reverse
                } else {
                    forward
                },
                "exchange witness original changed"
            );
        }
        ensure!(
            match self.phase.as_str() {
                "prepared" =>
                    generation == base + 1
                        && self.witness.is_none()
                        && self.current_binding.is_none()
                        && self.accepted_generation.is_none(),
                "refused" =>
                    self.recorded_generation == Some(base + 2)
                        && self.witness.is_none()
                        && self.current_binding.is_none()
                        && self.accepted_generation.is_none(),
                "exchanged" =>
                    self.recorded_generation == Some(base + 2)
                        && self.witness.is_some()
                        && self.current_binding.as_ref()
                            == Some(&self.current_receipt(prior)?.commitment()?)
                        && self.accepted_generation.is_none(),
                "committed" =>
                    self.recorded_generation == Some(base + 3)
                        && self.witness.is_some()
                        && self.current_binding.as_ref()
                            == Some(&self.current_receipt(prior)?.commitment()?)
                        && self.accepted_generation == Some(generation),
                "rollback_prepared" =>
                    matches!(self.recorded_generation, Some(g) if g == base + 3 || g == base + 4)
                        && self.witness.is_some()
                        && self.current_binding.as_ref()
                            == Some(&self.current_receipt(prior)?.commitment()?)
                        && self.accepted_generation.is_none(),
                "rollback_refused" =>
                    matches!(self.recorded_generation, Some(g) if g == base + 4 || g == base + 5)
                        && self.witness.is_some()
                        && self.current_binding.as_ref()
                            == Some(&self.current_receipt(prior)?.commitment()?)
                        && self.accepted_generation.is_none(),
                "rolled_back" =>
                    matches!(self.recorded_generation, Some(g) if g == base + 4 || g == base + 5)
                        && self.witness.is_some()
                        && self.current_binding.as_ref()
                            == Some(&self.current_receipt(prior)?.commitment()?)
                        && self.accepted_generation == Some(generation),
                "unknown_after_crash" =>
                    self.recorded_generation
                        .is_some_and(|g| g >= base + 2 && g <= base + 5)
                        && self.current_binding.is_none()
                        && self.accepted_generation.is_none(),
                _ => false,
            },
            "unconfirmed exchange state"
        );
        ensure!(
            self.binding == self.commitment()?,
            "exchange intent binding changed"
        );
        let mut reserved = self.clone();
        reserved.reserve(prior)?;
        ensure!(
            self.capacity == reserved.capacity,
            "exchange reservation changed"
        );
        Ok(())
    }
}
fn source(workspace: &Workspace, claim: &Claim, linked: bool) -> Result<Value> {
    ensure!(
        workspace.native_workspace_id()? == claim.workspace,
        "exchange workspace changed"
    );
    let mut raw = workspace.read(KEY)?.context("exchange lifecycle missing")?;
    let epoch = json!(1);
    ensure!(
        raw.get(MARKER) == if linked { Some(&epoch) } else { None },
        "exchange epoch changed"
    );
    let object = raw.as_object_mut().context("invalid exchange lifecycle")?;
    object.remove(MARKER);
    ensure!(
        object.remove(super::MARKER) == Some(json!(1)),
        "fresh writer epoch missing"
    );
    let saved: Saved = serde_json::from_value(raw)?;
    let prior = super::load(workspace)?.context("prior exchange receipt missing")?;
    ensure!(
        prior.version == 3
            && prior.phase == Phase::Committed
            && digest(&prior)? == claim.prior
            && saved.data_paths.len() == 1
            && saved.data_paths.get(&claim.service) == Some(&prior.target),
        "exchange selection link changed"
    );
    ensure!(
        saved.desired.is_empty()
            && saved.owners.is_empty()
            && saved.pending.is_none()
            && saved.suspended.is_empty()
            && saved.installed.is_empty()
            && saved.selections.is_empty()
            && saved.launches.is_empty()
            && saved.receipts.is_empty()
            && saved.audit.is_empty()
            && saved.attempts.is_empty()
            && matches!(
                saved.phase.as_str(),
                "generation_committed" | "stopped" | "configured"
            ),
        "exchange target not quiescent"
    );
    let inventory = Inventory::load(&saved.root)?;
    inventory.verify_lock()?;
    let manifest = inventory
        .services
        .get(&claim.service)
        .context("exchange service missing")?;
    ensure!(
        inventory.root == saved.root
            && inventory.digest == saved.digest
            && claim.catalog == inventory.digest
            && claim.definition == digest(&("generated-config-definition-v1", manifest))?,
        "exchange declaration changed"
    );
    Ok(manifest.clone())
}
fn names(parent: &Path, prior: &Record, intent: &Intent) -> Result<()> {
    let held = stage::absolute(parent)?;
    ensure!(
        stage::Identity::held(&held)? == prior.parent,
        "exchange parent replaced"
    );
    let expected = BTreeSet::from([prior.target.clone(), intent.candidate.name.clone()]);
    let mut seen = BTreeSet::new();
    for entry in fs::read_dir(format!("/proc/self/fd/{}", held.as_raw_fd()))? {
        let name = entry?
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid exchange sibling"))?;
        ensure!(
            seen.len() < 2 && expected.contains(&name) && seen.insert(name),
            "foreign exchange sibling"
        );
    }
    ensure!(seen == expected, "exchange generation missing");
    Ok(())
}
fn render(manifest: &Value, parent: &Path, prior: &Record, intent: &Intent) -> Result<()> {
    let mut manifest = manifest.clone();
    crate::endpoints::project(&mut manifest, &intent.claim.expected)?;
    let config = Config::with_root(&manifest, Some(&parent.join(&prior.target)))?;
    ensure!(
        config.ports == intent.claim.expected,
        "exchange projection changed"
    );
    let mut expected = config
        .generated_files()
        .map(|(p, b)| {
            (
                p.to_str().map(str::to_owned),
                b.len() as u64,
                hash(b.as_bytes()),
            )
        })
        .collect::<Vec<_>>();
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    ensure!(
        expected
            == intent
                .candidate
                .files
                .iter()
                .map(|f| (Some(f.path.clone()), f.size, f.sha256.clone()))
                .collect::<Vec<_>>(),
        "exchange rendering changed"
    );
    Ok(())
}
fn linked(workspace: &Workspace, prior: &Record, intent: &Intent) -> Result<()> {
    intent.valid(prior)?;
    let snapshot = workspace.snapshot()?;
    ensure!(
        snapshot.minimum_reader_version() == 3
            && snapshot.documents.len() == 3
            && snapshot.generation
                == intent
                    .recorded_generation
                    .unwrap_or(intent.claim.generation + 1)
            && snapshot.documents.get(super::DOCUMENT) == Some(&serde_json::to_value(prior)?)
            && snapshot.documents.get(DOCUMENT) == Some(&serde_json::to_value(intent)?),
        "exchange native links changed"
    );
    Ok(())
}
fn capacity(workspace: &Workspace, prior: &Record, intent: &Intent, saved: &Value) -> Result<()> {
    let mut projected = serde_json::to_value(workspace.snapshot()?)?;
    projected["generation"] = json!(intent.claim.generation + 5);
    projected["documents"][KEY] = saved.clone();
    let mut future = intent.future(prior)?;
    let budget = serde_json::to_vec(intent)?.len();
    let used = serde_json::to_vec(&future)?.len();
    ensure!(used <= budget, "terminal exchange capacity");
    future["capacity"] = json!("x".repeat(budget - used));
    projected["documents"][DOCUMENT] = future;
    let projected: lasso_state::Snapshot = serde_json::from_value(projected)?;
    projected.validate()?;
    Ok(())
}

pub(in crate::runtime::generated_config) struct Permit<'a> {
    workspace: &'a Workspace,
    prior: Record,
    intent: Intent,
    parent: PathBuf,
    authorize: &'a mut dyn FnMut() -> Result<()>,
    used: bool,
}
impl Permit<'_> {
    pub(in crate::runtime::generated_config) fn begin(&mut self) -> Result<()> {
        ensure!(!self.used, "exchange permit consumed");
        self.used = true;
        Ok(())
    }
    pub(in crate::runtime::generated_config) fn path(&self) -> &str {
        &self.intent.changed
    }
    pub(in crate::runtime::generated_config) fn check(
        &self,
        old: &mut stage::Stage,
        candidate: &mut stage::Stage,
    ) -> Result<()> {
        ensure!(
            matches!(self.intent.phase.as_str(), "prepared" | "rollback_prepared")
                && self.intent.recorded_generation.is_some(),
            "exchange permit unavailable"
        );
        linked(self.workspace, &self.prior, &self.intent)?;
        let manifest = source(self.workspace, &self.intent.claim, true)?;
        names(&self.parent, &self.prior, &self.intent)?;
        render(&manifest, &self.parent, &self.prior, &self.intent)?;
        ensure!(
            old.name == self.prior.target && candidate.name == self.intent.candidate.name,
            "exchange permit names changed"
        );
        let (current, backup) = self.intent.frames(&self.prior)?;
        current.same_stage(old, &self.parent)?;
        backup.same_stage(candidate, &self.parent)?;
        linked(self.workspace, &self.prior, &self.intent)
    }
    pub(in crate::runtime::generated_config) fn authorize(&mut self) -> Result<()> {
        linked(self.workspace, &self.prior, &self.intent)?;
        (self.authorize)()?;
        self.expiry()
    }
    pub(in crate::runtime::generated_config) fn expiry(&self) -> Result<()> {
        linked(self.workspace, &self.prior, &self.intent)?;
        ensure!(self.intent.claim.current(), "exchange claim expired");
        Ok(())
    }
}

pub(in crate::runtime::generated_config) struct Prepared {
    owner: writer::Committed,
    selected: selected::Selected,
    stage: stage::Stage,
    intent: Intent,
    attempted: bool,
    rollback_attempted: bool,
    poisoned: bool,
}
impl Prepared {
    pub(in crate::runtime::generated_config) fn prepare(
        mut owner: writer::Committed,
        claim: Claim,
        mut authorize: impl FnMut() -> Result<()>,
    ) -> Result<Self> {
        owner.verify()?;
        let workspace = &owner.runtime.workspace;
        let snapshot = workspace.snapshot()?;
        ensure!(
            owner.runtime.blocked
                && !owner.runtime.broker_profile
                && owner.runtime.broker.is_none()
                && snapshot.documents.len() == 2
                && snapshot.documents.contains_key(KEY)
                && snapshot.documents.contains_key(super::DOCUMENT)
                && snapshot.minimum_reader_version() == 3
                && claim.valid()
                && claim.current()
                && snapshot.generation == claim.generation
                && claim.prior == digest(&owner.record)?,
            "stale exchange owner"
        );
        let manifest = source(workspace, &claim, false)?;
        authorize()?;
        ensure!(claim.current(), "exchange claim expired");
        let selected =
            selected::Selected::reserve(&manifest, &owner.parent.join(&owner.record.target))?;
        ensure!(
            selected.addresses() == claim.expected,
            "exchange selection changed"
        );
        let mut stage = stage::Stage::write(stage::absolute(&owner.parent)?, selected.config())?;
        let mut files = stage.facts();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let changed = owner
            .record
            .files
            .iter()
            .zip(&files)
            .filter(|(a, b)| a.size != b.size || a.sha256 != b.sha256)
            .map(|(a, _)| a.path.clone())
            .collect::<Vec<_>>();
        ensure!(
            changed.len() == 1,
            "exactly one changed endpoint file required"
        );
        let generation = claim.generation;
        let mut intent = Intent {
            version: 1,
            claim,
            phase: "prepared".into(),
            candidate: Generation {
                name: stage.name.clone(),
                parent: stage.parent_identity()?,
                root: stage.identity.clone(),
                directories: stage.directory_facts()?,
                files,
            },
            changed: changed[0].clone(),
            binding: String::new(),
            witness: None,
            current_binding: None,
            accepted_generation: None,
            recorded_generation: Some(generation + 1),
            capacity: String::new(),
        };
        intent.binding = intent.commitment()?;
        intent.reserve(&owner.record)?;
        intent.valid(&owner.record)?;
        names(&owner.parent, &owner.record, &intent)?;
        owner.record.same_stage(&mut owner.stage, &owner.parent)?;
        stage.verify()?;
        let manifest = source(&owner.runtime.workspace, &intent.claim, false)?;
        selected.verify(&manifest, &owner.parent.join(&owner.record.target))?;
        render(&manifest, &owner.parent, &owner.record, &intent)?;
        let mut saved = owner
            .runtime
            .workspace
            .read(KEY)?
            .context("exchange lifecycle missing")?;
        saved[MARKER] = json!(1);
        capacity(&owner.runtime.workspace, &owner.record, &intent, &saved)?;
        authorize()?;
        ensure!(intent.claim.current(), "exchange claim expired");
        owner
            .runtime
            .workspace
            .commit_observed_with_minimum_reader(
                intent.claim.generation,
                vec![
                    Change::put(KEY, saved),
                    Change::put(DOCUMENT, serde_json::to_value(&intent)?),
                ],
                3,
                |_| {},
            )?;
        let mut prepared = Self {
            owner,
            selected,
            stage,
            intent,
            attempted: false,
            rollback_attempted: false,
            poisoned: false,
        };
        prepared.verify()?;
        Ok(prepared)
    }
    pub(in crate::runtime::generated_config) fn snapshot(&self) -> Result<lasso_state::Snapshot> {
        Ok(self.owner.runtime.workspace.snapshot()?)
    }
    fn record_effect(&mut self, next: Intent) -> Result<()> {
        self.record_effect_observed(next, |_| {}, None)
    }
    fn record_effect_observed(
        &mut self,
        mut next: Intent,
        observe: impl FnMut(lasso_state::CommitPhase),
        authority: Option<&mut dyn FnMut() -> Result<()>>,
    ) -> Result<()> {
        linked(
            &self.owner.runtime.workspace,
            &self.owner.record,
            &self.intent,
        )?;
        next.recorded_generation = Some(
            self.owner
                .runtime
                .workspace
                .generation()?
                .checked_add(1)
                .context("exchange generation overflow")?,
        );
        next.reserve(&self.owner.record)?;
        next.valid(&self.owner.record)?;
        let value = serde_json::to_value(&next)?;
        if let Some(authorize) = authority {
            // Metadata reservation/encoding cannot extend the effect authority window.
            self.verify()?;
            authorize()?;
            // The final authority callback may have delayed or changed a leaf.
            self.verify()?;
            ensure!(self.intent.claim.current(), "exchange claim expired");
        }
        self.poisoned = true;
        self.owner.runtime.workspace.commit_observed(
            self.intent
                .recorded_generation
                .context("legacy exchange cannot record effects")?,
            vec![Change::put(DOCUMENT, value)],
            observe,
        )?;
        linked(&self.owner.runtime.workspace, &self.owner.record, &next)?;
        self.intent = next;
        self.poisoned = false;
        Ok(())
    }
    pub(in crate::runtime::generated_config) fn exchange(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
        mut observe: impl FnMut(&str),
    ) -> Result<()> {
        self.exchange_inner(&mut authorize, &mut observe, false)
    }
    pub(in crate::runtime::generated_config) fn unsupported(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        self.exchange_inner(&mut authorize, &mut |_| {}, true)
    }
    fn exchange_inner(
        &mut self,
        authorize: &mut dyn FnMut() -> Result<()>,
        observe: &mut dyn FnMut(&str),
        unsupported: bool,
    ) -> Result<()> {
        ensure!(
            !self.attempted
                && !self.poisoned
                && self.intent.phase == "prepared"
                && self.intent.recorded_generation.is_some(),
            "exchange attempt already consumed"
        );
        self.verify()?;
        self.attempted = true;
        self.poisoned = true;
        let outcome = {
            let mut permit = Permit {
                workspace: &self.owner.runtime.workspace,
                prior: self.owner.record.clone(),
                intent: self.intent.clone(),
                parent: self.owner.parent.clone(),
                authorize,
                used: false,
            };
            stage::swap_file(
                &mut self.owner.stage,
                &mut self.stage,
                &mut permit,
                observe,
                unsupported,
            )
        };
        match outcome {
            Ok(witness) => {
                let mut next = self.intent.clone();
                next.phase = "exchanged".into();
                next.witness = Some(witness);
                next.current_binding =
                    Some(next.current_receipt(&self.owner.record)?.commitment()?);
                self.record_effect(next)?;
                observe("witness-committed");
                self.verify()
            }
            Err(error) => {
                let mut next = self.intent.clone();
                next.phase = if error.uncertain {
                    "unknown_after_crash"
                } else {
                    "refused"
                }
                .into();
                next.current_binding = None;
                next.accepted_generation = None;
                let recorded = self.record_effect(next);
                if error.uncertain {
                    self.poisoned = true;
                }
                if let Err(record) = recorded {
                    return Err(record.context("exchange outcome could not be recorded"));
                }
                Err(error.cause)
            }
        }
    }
    pub(in crate::runtime::generated_config) fn prepare_rollback(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        ensure!(
            !self.poisoned
                && !self.rollback_attempted
                && matches!(self.intent.phase.as_str(), "exchanged" | "committed"),
            "confirmed forward witness required"
        );
        self.verify()?;
        let mut next = self.intent.clone();
        next.phase = "rollback_prepared".into();
        next.accepted_generation = None;
        self.record_effect_observed(next, |_| {}, Some(&mut authorize))?;
        self.verify()
    }
    pub(in crate::runtime::generated_config) fn rollback(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
        mut observe: impl FnMut(&str),
    ) -> Result<()> {
        self.rollback_inner(&mut authorize, &mut observe, false, &mut |_| {})
    }
    pub(in crate::runtime::generated_config) fn rollback_observed(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
        mut persist: impl FnMut(lasso_state::CommitPhase),
    ) -> Result<()> {
        self.rollback_inner(&mut authorize, &mut |_| {}, false, &mut persist)
    }
    pub(in crate::runtime::generated_config) fn rollback_unsupported(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        self.rollback_inner(&mut authorize, &mut |_| {}, true, &mut |_| {})
    }
    fn rollback_inner(
        &mut self,
        authorize: &mut dyn FnMut() -> Result<()>,
        observe: &mut dyn FnMut(&str),
        unsupported: bool,
        persist: &mut dyn FnMut(lasso_state::CommitPhase),
    ) -> Result<()> {
        ensure!(
            !self.poisoned && !self.rollback_attempted && self.intent.phase == "rollback_prepared",
            "inverse attempt unavailable"
        );
        self.verify()?;
        self.rollback_attempted = true;
        self.poisoned = true;
        let outcome = {
            let mut permit = Permit {
                workspace: &self.owner.runtime.workspace,
                prior: self.owner.record.clone(),
                intent: self.intent.clone(),
                parent: self.owner.parent.clone(),
                authorize,
                used: false,
            };
            stage::swap_file(
                &mut self.owner.stage,
                &mut self.stage,
                &mut permit,
                observe,
                unsupported,
            )
        };
        match outcome {
            Ok(witness) => {
                let mut next = self.intent.clone();
                next.phase = "rolled_back".into();
                next.witness = Some(witness);
                next.current_binding =
                    Some(next.current_receipt(&self.owner.record)?.commitment()?);
                next.accepted_generation = Some(
                    self.owner
                        .runtime
                        .workspace
                        .generation()?
                        .checked_add(1)
                        .context("inverse generation overflow")?,
                );
                self.record_effect_observed(next, persist, None)?;
                observe("rollback-committed");
                self.verify()
            }
            Err(error) => {
                let mut next = self.intent.clone();
                next.phase = if error.uncertain {
                    "unknown_after_crash"
                } else {
                    "rollback_refused"
                }
                .into();
                if error.uncertain {
                    next.current_binding = None;
                }
                next.accepted_generation = None;
                let recorded = self.record_effect(next);
                if error.uncertain {
                    self.poisoned = true;
                }
                recorded.context("inverse outcome could not be recorded")?;
                Err(error.cause)
            }
        }
    }
    pub(in crate::runtime::generated_config) fn commit(
        &mut self,
        authorize: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        self.commit_observed(authorize, |_| {})
    }
    pub(in crate::runtime::generated_config) fn commit_observed(
        &mut self,
        mut authorize: impl FnMut() -> Result<()>,
        observe: impl FnMut(lasso_state::CommitPhase),
    ) -> Result<()> {
        ensure!(
            !self.poisoned && self.intent.phase == "exchanged",
            "confirmed exchange required"
        );
        self.verify()?;
        let mut next = self.intent.clone();
        next.phase = "committed".into();
        next.accepted_generation = Some(
            self.owner
                .runtime
                .workspace
                .generation()?
                .checked_add(1)
                .context("exchange generation overflow")?,
        );
        self.record_effect_observed(next, observe, Some(&mut authorize))?;
        self.verify()
    }
    pub(in crate::runtime::generated_config) fn verify(&mut self) -> Result<()> {
        ensure!(!self.poisoned, "exchange owner requires inspection");
        linked(
            &self.owner.runtime.workspace,
            &self.owner.record,
            &self.intent,
        )?;
        let manifest = source(&self.owner.runtime.workspace, &self.intent.claim, true)?;
        names(&self.owner.parent, &self.owner.record, &self.intent)?;
        let (current, backup) = self.intent.frames(&self.owner.record)?;
        current.same_stage(&mut self.owner.stage, &self.owner.parent)?;
        backup.same_stage(&mut self.stage, &self.owner.parent)?;
        self.selected.verify(
            &manifest,
            &self.owner.parent.join(&self.owner.record.target),
        )?;
        render(
            &manifest,
            &self.owner.parent,
            &self.owner.record,
            &self.intent,
        )?;
        linked(
            &self.owner.runtime.workspace,
            &self.owner.record,
            &self.intent,
        )
    }
}

pub(in crate::runtime::generated_config) fn inspect(
    workspace: &Workspace,
    parent: &Path,
) -> Result<()> {
    let snapshot = workspace.snapshot()?;
    let prior: Record = serde_json::from_value(
        workspace
            .read(super::DOCUMENT)?
            .context("prior receipt missing")?,
    )?;
    let intent: Intent = serde_json::from_value(
        workspace
            .read(DOCUMENT)?
            .context("exchange intent missing")?,
    )?;
    linked(workspace, &prior, &intent)?;
    let manifest = source(workspace, &intent.claim, true)?;
    names(parent, &prior, &intent)?;
    render(&manifest, parent, &prior, &intent)?;
    let (current, backup) = intent.frames(&prior)?;
    let mut old = stage::ReadOnly::open(
        stage::absolute(parent)?,
        &prior.target,
        &prior.parent,
        current
            .directories
            .as_ref()
            .context("prior directories missing")?,
        &current.files,
    )?;
    let mut candidate = stage::ReadOnly::open(
        stage::absolute(parent)?,
        &intent.candidate.name,
        &prior.parent,
        backup
            .directories
            .as_ref()
            .context("backup directories missing")?,
        &backup.files,
    )?;
    old.verify()?;
    candidate.verify()?;
    names(parent, &prior, &intent)?;
    ensure!(
        workspace.snapshot()? == snapshot,
        "exchange native state changed"
    );
    linked(workspace, &prior, &intent)
}
