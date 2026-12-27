//! Test-only first-fresh-writer ledger; no normal Runtime entry or activation.
pub(super) mod exchange;
use super::*;
use chrono::Utc;
use lasso_state::{Change, Workspace};
use serde_json::Value;
const DOCUMENT: &str = "generated-config-v1";
const MARKER: &str = "generated_config_epoch";
const LIMIT: usize = 65536;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Claim {
    pub(super) operation: String,
    pub(super) actor: String,
    pub(super) workspace: String,
    pub(super) generation: u64,
    pub(super) service: String,
    pub(super) catalog: String,
    pub(super) definition: String,
    pub(super) expires_at: String,
}
impl Claim {
    pub(super) fn valid(&self) -> bool {
        self.operation
            .strip_prefix("generated-config-operation-")
            .is_some_and(|id| {
                id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            && [
                self.actor.as_str(),
                &self.workspace,
                &self.catalog,
                &self.definition,
            ]
            .into_iter()
            .all(hex)
            && part(&self.service).is_ok()
            && self.generation.checked_add(2).is_some()
            && self.expires_at.len() == 24
            && chrono::DateTime::parse_from_rfc3339(&self.expires_at).is_ok()
    }
    pub(super) fn current(&self) -> bool {
        chrono::DateTime::parse_from_rfc3339(&self.expires_at)
            .is_ok_and(|expiry| expiry.with_timezone(&Utc) > Utc::now())
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Prepared,
    Committed,
    UnknownAfterCrash,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selection: Option<Vec<std::net::SocketAddr>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directories: Option<Vec<stage::DirectoryFact>>,
    claim: Claim,
    phase: Phase,
    stage: String,
    target: String,
    parent: stage::Identity,
    root: stage::Identity,
    files: Vec<stage::FileFact>,
    binding: String,
    accepted_generation: Option<u64>,
    capacity: String,
}
fn digest(value: &impl Serialize) -> Result<String> {
    Ok(hash(&serde_json::to_vec(value)?))
}
pub(super) fn target(claim: &Claim) -> Result<String> {
    Ok(format!(
        "generated-config-{}",
        &digest(&("generated-config-target-v1", claim))?[..32]
    ))
}
impl Record {
    fn commitment(&self) -> Result<String> {
        let original = digest(&(
            "generated-config-first-writer-v1",
            &self.claim,
            &self.stage,
            &self.target,
            &self.parent,
            &self.root,
            &self.files,
        ))?;
        let selected = match &self.selection {
            None => original,
            Some(addresses) => {
                digest(&("generated-config-selected-writer-v2", original, addresses))?
            }
        };
        match &self.directories {
            None => Ok(selected),
            Some(directories) => {
                digest(&("generated-config-recorded-writer-v3", selected, directories))
            }
        }
    }

    fn reserve(&mut self) -> Result<()> {
        self.capacity.clear();
        let mut future = self.clone();
        future.phase = Phase::UnknownAfterCrash;
        future.accepted_generation = None;
        let unknown = serde_json::to_vec(&future)?.len();
        future.phase = Phase::Committed;
        future.accepted_generation = Some(u64::MAX);
        let committed = serde_json::to_vec(&future)?.len();
        let size = unknown
            .max(committed)
            .checked_add(512)
            .context("writer reservation overflow")?
            .div_ceil(1024)
            * 1024;
        ensure!(size <= LIMIT, "writer receipt capacity");
        let current = serde_json::to_vec(self)?.len();
        ensure!(current <= size, "writer receipt capacity");
        self.capacity = "x".repeat(size - current);
        Ok(())
    }
    fn valid(&self) -> Result<()> {
        ensure!(
            matches!(
                (
                    self.version,
                    self.selection.is_some(),
                    self.directories.is_some()
                ),
                (1, false, false) | (2, true, false) | (3, true, true)
            ) && self.claim.valid()
                && self.parent.valid()
                && self.root.valid(),
            "invalid writer binding"
        );
        if let Some(addresses) = &self.selection {
            ensure!(
                addresses.len() <= 256
                    && addresses
                        .iter()
                        .all(|a| a.ip() == std::net::Ipv4Addr::LOCALHOST && a.port() > 0)
                    && addresses.iter().collect::<BTreeSet<_>>().len() == addresses.len(),
                "invalid selected addresses"
            );
        }
        ensure!(
            self.stage
                .strip_prefix("generated-stage-")
                .is_some_and(|id| {
                    id.len() == 32
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                }),
            "invalid writer stage"
        );
        ensure!(self.target == target(&self.claim)?, "invalid writer target");
        ensure!(
            self.files.len() <= 256
                && self.files.iter().all(stage::FileFact::valid)
                && self
                    .files
                    .windows(2)
                    .all(|pair| pair[0].path < pair[1].path),
            "invalid writer facts"
        );
        if let Some(directories) = &self.directories {
            let mut expected = BTreeSet::from([String::new(), "data".into(), ".state".into()]);
            for file in &self.files {
                let pieces = file.path.split('/').collect::<Vec<_>>();
                for end in 1..pieces.len() {
                    expected.insert(pieces[..end].join("/"));
                }
            }
            ensure!(
                directories.len() <= 259
                    && directories.iter().all(stage::DirectoryFact::valid)
                    && directories.windows(2).all(|p| p[0].path < p[1].path)
                    && directories
                        .iter()
                        .map(|d| d.path.clone())
                        .collect::<BTreeSet<_>>()
                        == expected
                    && directories
                        .first()
                        .is_some_and(|d| d.path.is_empty() && d.identity == self.root),
                "invalid recorded directory facts"
            );
        }
        let total = self
            .files
            .iter()
            .try_fold(0_u64, |total, file| total.checked_add(file.size))
            .context("writer size overflow")?;
        ensure!(
            total <= 4 * 1024 * 1024 && self.binding == self.commitment()?,
            "invalid writer commitment"
        );
        ensure!(
            match self.phase {
                Phase::Committed =>
                    self.accepted_generation == self.claim.generation.checked_add(2),
                Phase::Prepared | Phase::UnknownAfterCrash => self.accepted_generation.is_none(),
            },
            "invalid writer outcome"
        );
        let mut reserved = self.clone();
        reserved.reserve()?;
        ensure!(
            reserved.capacity == self.capacity,
            "invalid writer reservation"
        );
        Ok(())
    }
    fn source(
        &self,
        workspace: &Workspace,
        parent: &Path,
        selected: Option<&selected::Selected>,
    ) -> Result<()> {
        let manifest = source_current(workspace, &self.claim)?;
        match (&self.selection, selected) {
            (None, None) => Ok(()),
            (Some(addresses), Some(held)) => {
                ensure!(addresses == held.addresses(), "writer reservation changed");
                held.verify(&manifest, &parent.join(&self.target))?;
                let mut expected: Vec<_> = held
                    .config()
                    .generated_files()
                    .map(|(p, bytes)| {
                        (
                            p.to_str().map(str::to_owned),
                            bytes.len() as u64,
                            hash(bytes.as_bytes()),
                        )
                    })
                    .collect();
                expected.sort_by(|a, b| a.0.cmp(&b.0));
                let actual: Vec<_> = self
                    .files
                    .iter()
                    .map(|f| (Some(f.path.clone()), f.size, f.sha256.clone()))
                    .collect();
                ensure!(expected == actual, "selected writer rendering changed");
                Ok(())
            }
            _ => bail!("original selected writer reservation required"),
        }
    }
    fn same_stage(&self, stage: &mut stage::Stage, parent: &Path) -> Result<()> {
        stage.verify()?;
        ensure!(
            stage.parent_identity()? == self.parent
                && stage::Identity::held(&stage::absolute(parent)?)? == self.parent
                && stage.identity == self.root,
            "writer parent or root changed"
        );
        let mut files = stage.facts();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        ensure!(files == self.files, "writer facts changed");
        if let Some(directories) = &self.directories {
            ensure!(
                *directories == stage.directory_facts()?,
                "recorded directories changed"
            );
        }
        Ok(())
    }
}

pub(super) fn committed_owner(
    workspace: &Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
) -> Result<()> {
    ensure!(
        record.version == 3
            && record.phase == Phase::Committed
            && stage.accepted_as(&record.target)
            && workspace.read(DOCUMENT)? == Some(serde_json::to_value(record)?),
        "confirmed committed writer required"
    );
    record.same_stage(stage, parent)?;
    let mut inspection = Inspection::open(workspace, parent)?;
    ensure!(
        inspection.outcome() == "committed",
        "committed writer outcome changed"
    );
    inspection.verify()
}

pub(super) struct Inspection<'a> {
    workspace: &'a Workspace,
    snapshot: lasso_state::Snapshot,
    parent: PathBuf,
    record: Record,
    view: stage::ReadOnly,
    outcome: &'static str,
}
impl<'a> Inspection<'a> {
    pub(super) fn open(workspace: &'a Workspace, parent: &Path) -> Result<Self> {
        use std::os::fd::AsRawFd;
        let snapshot = workspace.snapshot()?;
        let record = load(workspace)?.context("recorded writer missing")?;
        ensure!(
            record.version == 3,
            "recorded directory inspection unavailable"
        );
        let held = stage::absolute(parent)?;
        ensure!(
            stage::Identity::held(&held)? == record.parent,
            "recorded parent replaced"
        );
        let mut entries = BTreeSet::new();
        for entry in fs::read_dir(format!("/proc/self/fd/{}", held.as_raw_fd()))? {
            ensure!(entries.is_empty(), "ambiguous recorded generation names");
            entries.insert(
                entry?
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("invalid recorded name"))?,
            );
        }
        let name = entries
            .iter()
            .next()
            .context("recorded generation missing")?;
        let outcome = match (&record.phase, name.as_str()) {
            (Phase::Prepared, n) if n == record.stage => "prepared-stage",
            (Phase::Prepared, n) if n == record.target => "published-prepared",
            (Phase::Committed, n) if n == record.target => "committed",
            _ => bail!("recorded generation outcome uncertain"),
        };
        let view = stage::ReadOnly::open(
            held,
            name,
            &record.parent,
            record
                .directories
                .as_ref()
                .context("missing recorded directories")?,
            &record.files,
        )?;
        let mut inspection = Self {
            workspace,
            snapshot,
            parent: parent.into(),
            record,
            view,
            outcome,
        };
        inspection.verify()?;
        Ok(inspection)
    }
    fn parent_current(&self) -> Result<()> {
        use std::os::fd::AsRawFd;
        let held = stage::absolute(&self.parent)?;
        ensure!(
            stage::Identity::held(&held)? == self.record.parent,
            "recorded parent replaced"
        );
        let expected = if self.outcome == "prepared-stage" {
            &self.record.stage
        } else {
            &self.record.target
        };
        let mut count = 0;
        for entry in fs::read_dir(format!("/proc/self/fd/{}", held.as_raw_fd()))? {
            ensure!(
                count == 0 && entry?.file_name() == std::ffi::OsStr::new(expected),
                "recorded generation names changed"
            );
            count += 1;
        }
        ensure!(count == 1, "recorded generation missing");
        Ok(())
    }
    pub(super) fn verify(&mut self) -> Result<()> {
        self.parent_current()?;
        ensure!(
            self.workspace.snapshot()? == self.snapshot,
            "recorded native state changed"
        );
        let mut manifest = source_current(self.workspace, &self.record.claim)?;
        let addresses = self
            .record
            .selection
            .as_ref()
            .context("recorded selection missing")?;
        crate::endpoints::project(&mut manifest, addresses)?;
        let config = Config::with_root(&manifest, Some(&self.parent.join(&self.record.target)))?;
        ensure!(config.ports == *addresses, "recorded selection changed");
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
                == self
                    .record
                    .files
                    .iter()
                    .map(|f| (Some(f.path.clone()), f.size, f.sha256.clone()))
                    .collect::<Vec<_>>(),
            "recorded rendering changed"
        );
        self.view.verify()?;
        self.parent_current()?;
        ensure!(
            self.workspace.snapshot()? == self.snapshot,
            "recorded native state changed"
        );
        Ok(())
    }
    pub(super) fn outcome(&self) -> &str {
        self.outcome
    }
}

pub(super) fn load(workspace: &Workspace) -> Result<Option<Record>> {
    let snapshot = workspace.snapshot()?;
    let value = snapshot.documents.get(DOCUMENT);
    let marker = snapshot.documents.get(KEY).and_then(|v| v.get(MARKER));
    if value.is_none() && marker.is_none() {
        ensure!(
            snapshot.minimum_reader_version() < 3,
            "missing writer reader link"
        );
        return Ok(None);
    }
    ensure!(
        snapshot.minimum_reader_version() == 3 && marker == Some(&json!(1)),
        "invalid writer reader link"
    );
    let record: Record = serde_json::from_value(value.context("missing writer ledger")?.clone())?;
    record.valid()?;
    ensure!(
        record.claim.workspace == workspace.native_workspace_id()?
            && snapshot.generation > record.claim.generation
            && record
                .accepted_generation
                .is_none_or(|generation| generation <= snapshot.generation),
        "writer workspace changed"
    );
    let paths = snapshot
        .documents
        .get(KEY)
        .and_then(|v| v.get("data_paths"))
        .and_then(Value::as_object)
        .context("missing writer lifecycle")?;
    match record.phase {
        Phase::Committed => ensure!(
            paths.get(&record.claim.service) == Some(&json!(record.target)),
            "missing committed writer selection"
        ),
        Phase::Prepared | Phase::UnknownAfterCrash => ensure!(
            !paths.contains_key(&record.claim.service),
            "uncommitted writer selection"
        ),
    }
    Ok(Some(record))
}
fn source_current(workspace: &Workspace, claim: &Claim) -> Result<Value> {
    let mut value = workspace.read(KEY)?.context("missing writer lifecycle")?;
    if let Some(marker) = value.get(MARKER) {
        ensure!(*marker == json!(1), "invalid writer marker");
        value
            .as_object_mut()
            .context("invalid writer lifecycle")?
            .remove(MARKER);
    }
    let saved: Saved = serde_json::from_value(value)?;
    ensure!(
        saved.desired.is_empty() && saved.owners.is_empty() && saved.pending.is_none(),
        "writer target not quiescent"
    );
    let inventory = Inventory::load(&saved.root)?;
    inventory.verify_lock()?;
    let manifest = inventory
        .services
        .get(&claim.service)
        .context("writer service missing")?;
    ensure!(
        inventory.root == saved.root
            && inventory.digest == saved.digest
            && claim.catalog == inventory.digest
            && claim.definition == digest(&("generated-config-definition-v1", manifest))?,
        "writer declaration changed"
    );
    Ok(manifest.clone())
}

fn lifecycle(workspace: &Workspace, service: &str) -> Result<Value> {
    let value = workspace.read(KEY)?.context("missing writer lifecycle")?;
    let paths = value
        .get("data_paths")
        .and_then(Value::as_object)
        .context("missing writer data paths")?;
    ensure!(
        !paths.contains_key(service),
        "fresh writer target already configured"
    );
    Ok(value)
}
fn capacity(workspace: &Workspace, record: &Record, saved: &Value) -> Result<()> {
    let mut projected = serde_json::to_value(workspace.snapshot()?)?;
    projected["minimumReaderVersion"] = json!(3);
    projected["generation"] = json!(record.claim.generation + 2);
    let mut terminal = record.clone();
    terminal.phase = Phase::Committed;
    terminal.accepted_generation = Some(record.claim.generation + 2);
    terminal.reserve()?;
    let mut saved = saved.clone();
    saved[MARKER] = json!(1);
    saved["data_paths"][&record.claim.service] = json!(record.target);
    projected["documents"][KEY] = saved;
    projected["documents"][DOCUMENT] = serde_json::to_value(terminal)?;
    ensure!(
        projected["documents"]
            .as_object()
            .context("invalid writer documents")?
            .len()
            <= 128,
        "writer document capacity"
    );
    let projected: lasso_state::Snapshot = serde_json::from_value(projected)?;
    projected.validate()?;
    Ok(())
}
pub(super) fn prepare(
    workspace: &mut Workspace,
    claim: Claim,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
) -> Result<Record> {
    prepare_observed(workspace, claim, stage, parent, authorize, |_| {})
}
fn prepare_observed(
    workspace: &mut Workspace,
    claim: Claim,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
    observe: impl FnMut(lasso_state::CommitPhase),
) -> Result<Record> {
    prepare_inner(workspace, claim, stage, parent, authorize, observe, None)
}
pub(super) fn prepare_selected(
    workspace: &mut Workspace,
    claim: Claim,
    stage: &mut stage::Stage,
    parent: &Path,
    selected: &selected::Selected,
    authorize: impl FnOnce() -> Result<()>,
) -> Result<Record> {
    prepare_inner(
        workspace,
        claim,
        stage,
        parent,
        authorize,
        |_| {},
        Some(selected),
    )
}
fn prepare_inner(
    workspace: &mut Workspace,
    claim: Claim,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
    observe: impl FnMut(lasso_state::CommitPhase),
    selected: Option<&selected::Selected>,
) -> Result<Record> {
    ensure!(
        claim.valid()
            && claim.workspace == workspace.native_workspace_id()?
            && claim.generation == workspace.generation()?,
        "stale writer claim"
    );
    ensure!(
        load(workspace)?.is_none(),
        "writer receipt already occupied"
    );
    let prior: Saved =
        serde_json::from_value(workspace.read(KEY)?.context("missing writer lifecycle")?)?;
    ensure!(
        prior.desired.is_empty() && prior.owners.is_empty() && prior.pending.is_none(),
        "writer target not quiescent"
    );
    stage.verify()?;
    let mut files = stage.facts();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let target = target(&claim)?;
    let mut record = Record {
        version: if selected.is_some() { 3 } else { 1 },
        selection: selected.map(|s| s.addresses().to_vec()),
        directories: selected.map(|_| stage.directory_facts()).transpose()?,
        claim,
        phase: Phase::Prepared,
        stage: stage.name.clone(),
        target,
        parent: stage.parent_identity()?,
        root: stage.identity.clone(),
        files,
        binding: String::new(),
        accepted_generation: None,
        capacity: String::new(),
    };
    record.binding = record.commitment()?;
    record.reserve()?;
    record.valid()?;
    record.same_stage(stage, parent)?;
    let mut saved = lifecycle(workspace, &record.claim.service)?;
    ensure!(saved.get(MARKER).is_none(), "writer marker occupied");
    capacity(workspace, &record, &saved)?;
    saved[MARKER] = json!(1);
    record.source(workspace, parent, selected)?;
    authorize()?;
    ensure!(record.claim.current(), "writer claim expired");
    workspace.commit_observed_with_minimum_reader(
        record.claim.generation,
        vec![
            Change::put(KEY, saved),
            Change::put(DOCUMENT, serde_json::to_value(&record)?),
        ],
        3,
        observe,
    )?;
    ensure!(
        workspace.read(DOCUMENT)? == Some(serde_json::to_value(&record)?),
        "writer intent uncommitted"
    );
    Ok(record)
}
pub(super) fn publish(
    workspace: &Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
) -> Result<()> {
    publish_inner(workspace, record, stage, parent, authorize, None)
}
pub(super) fn publish_selected(
    workspace: &Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    selected: &selected::Selected,
    authorize: impl FnOnce() -> Result<()>,
) -> Result<()> {
    publish_inner(workspace, record, stage, parent, authorize, Some(selected))
}
fn publish_inner(
    workspace: &Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
    selected: Option<&selected::Selected>,
) -> Result<()> {
    record.valid()?;
    let durable = load(workspace)?.context("missing prepared writer")?;
    ensure!(
        record.phase == Phase::Prepared
            && serde_json::to_value(&durable)? == serde_json::to_value(record)?
            && workspace.generation()? == record.claim.generation + 1
            && stage.name == record.stage,
        "writer intent changed"
    );
    record.same_stage(stage, parent)?;
    stage.publish_checked(
        &record.target,
        || {
            ensure!(
                workspace.generation()? == record.claim.generation + 1
                    && stage::Identity::held(&stage::absolute(parent)?)? == record.parent,
                "writer namespace changed"
            );
            record.source(workspace, parent, selected)?;
            authorize()?;
            ensure!(record.claim.current(), "writer claim expired");
            Ok(())
        },
        || Ok(()),
    )?;
    record.same_stage(stage, parent)
}

pub(super) fn complete(
    workspace: &mut Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
) -> Result<Record> {
    complete_observed(workspace, record, stage, parent, authorize, |_| {})
}
fn complete_observed(
    workspace: &mut Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
    observe: impl FnMut(lasso_state::CommitPhase),
) -> Result<Record> {
    complete_inner(workspace, record, stage, parent, authorize, observe, None)
}
pub(super) fn complete_selected(
    workspace: &mut Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    selected: &selected::Selected,
    authorize: impl FnOnce() -> Result<()>,
) -> Result<Record> {
    complete_inner(
        workspace,
        record,
        stage,
        parent,
        authorize,
        |_| {},
        Some(selected),
    )
}
fn complete_inner(
    workspace: &mut Workspace,
    record: &Record,
    stage: &mut stage::Stage,
    parent: &Path,
    authorize: impl FnOnce() -> Result<()>,
    observe: impl FnMut(lasso_state::CommitPhase),
    selected: Option<&selected::Selected>,
) -> Result<Record> {
    record.valid()?;
    let durable = load(workspace)?.context("missing prepared writer")?;
    ensure!(
        record.phase == Phase::Prepared
            && serde_json::to_value(&durable)? == serde_json::to_value(record)?
            && workspace.generation()? == record.claim.generation + 1,
        "writer intent changed"
    );
    ensure!(
        stage.accepted_as(&record.target),
        "writer generation not accepted"
    );
    record.same_stage(stage, parent)?;
    let mut saved = lifecycle(workspace, &record.claim.service)?;
    capacity(workspace, record, &saved)?;
    let mut committed = record.clone();
    committed.phase = Phase::Committed;
    committed.accepted_generation = Some(record.claim.generation + 2);
    committed.reserve()?;
    saved["data_paths"][&record.claim.service] = json!(record.target);
    record.source(workspace, parent, selected)?;
    authorize()?;
    ensure!(record.claim.current(), "writer claim expired");
    workspace.commit_observed_with_minimum_reader(
        record.claim.generation + 1,
        vec![
            Change::put(KEY, saved),
            Change::put(DOCUMENT, serde_json::to_value(&committed)?),
        ],
        3,
        observe,
    )?;
    record.same_stage(stage, parent)?;
    ensure!(
        workspace.read(DOCUMENT)? == Some(serde_json::to_value(&committed)?),
        "writer receipt uncommitted"
    );
    Ok(committed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    struct Root(Option<tempfile::TempDir>);
    impl Root {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
            Self(Some(root))
        }
        fn path(&self) -> &Path {
            self.0.as_ref().unwrap().path()
        }
        fn evidence(&mut self, phase: &str) {
            let root = self.0.take().unwrap().keep();
            fs::write(
                root.join("proof.json"),
                serde_json::to_vec(&json!({"phase":phase,
                "minimumReaderVersion":3,"runtimeAdoption":false,"freshWriterOnly":true}))
                .unwrap(),
            )
            .unwrap();
            eprintln!("Retained generated ledger proof {}", root.display());
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            if std::thread::panicking()
                && let Some(root) = self.0.take()
            {
                eprintln!("Retained failed generated ledger {}", root.keep().display());
            }
        }
    }
    #[derive(PartialEq, Eq)]
    struct Stamp {
        identity: (u64, u64, u64, u32, u32),
        mode: u32,
        size: u64,
        modified: (i64, i64),
        changed: (i64, i64),
        hash: String,
    }
    fn image(root: &Path) -> BTreeMap<PathBuf, Stamp> {
        fn visit(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Stamp>) {
            let m = fs::symlink_metadata(path).unwrap();
            assert!(!m.is_symlink());
            out.insert(
                path.strip_prefix(root).unwrap().to_owned(),
                Stamp {
                    identity: (m.dev(), m.ino(), m.nlink(), m.uid(), m.gid()),
                    mode: m.mode(),
                    size: m.len(),
                    modified: (m.mtime(), m.mtime_nsec()),
                    changed: (m.ctime(), m.ctime_nsec()),
                    hash: if m.is_file() {
                        hash(&fs::read(path).unwrap())
                    } else {
                        String::new()
                    },
                },
            );
            if m.is_dir() {
                for entry in fs::read_dir(path).unwrap() {
                    visit(root, &entry.unwrap().path(), out);
                }
            }
        }
        let mut out = BTreeMap::new();
        visit(root, root, &mut out);
        out
    }
    struct Fixture {
        workspace: Workspace,
        stage: stage::Stage,
        work: PathBuf,
        base: PathBuf,
        root: Root,
    }
    impl Fixture {
        fn new() -> Self {
            let root = Root::new();
            let work = root.path().join("work");
            let base = work.join(".service-lasso/native-state/services/run/demo");
            fs::create_dir(&work).unwrap();
            fs::set_permissions(&work, fs::Permissions::from_mode(0o700)).unwrap();
            let manifest = json!({"id":"demo","name":"Demo","ports":{"service":46217},
                "config":{"files":[{"path":"settings/port","content":"${SERVICE_PORT}"},
                    {"path":"settings/private","content":"ledger-private-content-canary"}]}});
            let catalog = root.path().join("catalog");
            fs::create_dir(&catalog).unwrap();
            fs::create_dir(catalog.join("demo")).unwrap();
            fs::write(
                catalog.join("demo/service.json"),
                serde_json::to_vec(&manifest).unwrap(),
            )
            .unwrap();
            let inventory = Inventory::load(&catalog).unwrap();
            let config = Config::parse(&inventory.services["demo"]).unwrap();
            let mut workspace = Workspace::open(&work).unwrap();
            let saved = Saved {
                root: inventory.root,
                digest: inventory.digest,
                ..Default::default()
            };
            workspace
                .commit(
                    0,
                    vec![Change::put(KEY, serde_json::to_value(saved).unwrap())],
                )
                .unwrap();
            for dir in [
                base.parent().unwrap().parent().unwrap(),
                base.parent().unwrap(),
                base.as_path(),
            ] {
                fs::create_dir(dir).unwrap();
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
            }
            workspace.enter_development_reconciliation().unwrap();
            let stage = stage::Stage::write(stage::absolute(&base).unwrap(), &config).unwrap();
            Self {
                workspace,
                stage,
                work,
                base,
                root,
            }
        }
        fn claim(&self) -> Claim {
            Claim {
                operation: format!("generated-config-operation-{}", "a".repeat(32)),
                actor: "b".repeat(64),
                workspace: self.workspace.native_workspace_id().unwrap(),
                generation: self.workspace.generation().unwrap(),
                service: "demo".into(),
                catalog: self.workspace.read(KEY).unwrap().unwrap()["digest"]
                    .as_str()
                    .unwrap()
                    .into(),
                definition: digest(&(
                    "generated-config-definition-v1",
                    &Inventory::load(&self.root.path().join("catalog"))
                        .unwrap()
                        .services["demo"],
                ))
                .unwrap(),
                expires_at: (Utc::now() + chrono::Duration::hours(1))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            }
        }
        fn prepared(&mut self) -> Record {
            let claim = self.claim();
            prepare(
                &mut self.workspace,
                claim,
                &mut self.stage,
                &self.base,
                || Ok(()),
            )
            .unwrap()
        }
    }
    #[test]
    fn original_selected_reservation_binds_the_durable_writer_and_unselected_helpers_refuse() {
        use std::net::TcpListener;
        let mut f = Fixture::new();
        let (preferred, next) = (0..128)
            .find_map(|_| {
                let preferred = TcpListener::bind(("127.0.0.1", 0)).ok()?;
                let port = preferred.local_addr().ok()?.port();
                let next = TcpListener::bind(("127.0.0.1", port.checked_add(1)?)).ok()?;
                Some((preferred, next))
            })
            .expect("private adjacent endpoint trial ports");
        let port = preferred.local_addr().unwrap().port();
        let manifest = json!({"id":"demo","name":"Demo","endpoints":[{"id":"web","label":"Web","kind":"network","direction":"inbound","bind":"127.0.0.1","exposure":"local","transport":"tcp","protocol":"http","port":{"strategy":"preferred","default":port,"range":{"start":port,"end":port+1}}}],"config":{"files":[{"path":"settings/port","content":"${endpoint.web.port}"},{"path":"settings/root","content":"${SERVICE_ROOT}"},{"path":"a/b","content":"nested"},{"path":"a-c","content":"sibling"}]}});
        let mut saved = f.workspace.read(KEY).unwrap().unwrap();
        let catalog = PathBuf::from(saved["root"].as_str().unwrap());
        fs::write(
            catalog.join("demo/service.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let inventory = Inventory::load(&catalog).unwrap();
        saved["digest"] = json!(inventory.digest);
        f.workspace
            .commit(
                f.workspace.generation().unwrap(),
                vec![Change::put(KEY, saved)],
            )
            .unwrap();
        let claim = f.claim();
        let target = format!(
            "generated-config-{}",
            &digest(&("generated-config-target-v1", &claim)).unwrap()[..32]
        );
        drop(next);
        let selected = selected::Selected::reserve(&manifest, &f.base.join(&target)).unwrap();
        assert_eq!(selected.addresses()[0].port(), port + 1);
        f.stage =
            stage::Stage::write(stage::absolute(&f.base).unwrap(), selected.config()).unwrap();
        let record = prepare_selected(
            &mut f.workspace,
            claim,
            &mut f.stage,
            &f.base,
            &selected,
            || Ok(()),
        )
        .unwrap();
        assert_eq!(record.version, 3);
        assert_eq!(record.selection.as_deref(), Some(selected.addresses()));
        let before = image(&f.work);
        assert!(publish(&f.workspace, &record, &mut f.stage, &f.base, || Ok(())).is_err());
        assert!(before == image(&f.work));
        assert!(!f.base.join(&target).exists());
        let wrong =
            selected::Selected::reserve(&json!({"id":"demo"}), &f.base.join(&target)).unwrap();
        assert!(
            publish_selected(&f.workspace, &record, &mut f.stage, &f.base, &wrong, || Ok(
                ()
            ))
            .is_err()
        );
        assert!(before == image(&f.work));
        publish_selected(
            &f.workspace,
            &record,
            &mut f.stage,
            &f.base,
            &selected,
            || Ok(()),
        )
        .unwrap();
        let before = image(&f.work);
        assert!(complete(&mut f.workspace, &record, &mut f.stage, &f.base, || Ok(())).is_err());
        assert!(before == image(&f.work));
        let receipt = complete_selected(
            &mut f.workspace,
            &record,
            &mut f.stage,
            &f.base,
            &selected,
            || Ok(()),
        )
        .unwrap();
        assert_eq!(receipt.selection.as_deref(), Some(selected.addresses()));
        assert_eq!(
            load(&f.workspace).unwrap().unwrap().selection,
            receipt.selection
        );
        assert_eq!(
            fs::read_to_string(f.base.join(&target).join("settings/port")).unwrap(),
            (port + 1).to_string()
        );
        assert_eq!(
            fs::read_to_string(f.base.join(&target).join("settings/root")).unwrap(),
            f.base.join(&target).to_str().unwrap()
        );
        assert_eq!(
            fs::read(f.base.join(&target).join("a/b")).unwrap(),
            b"nested"
        );
        assert_eq!(
            fs::read(f.base.join(&target).join("a-c")).unwrap(),
            b"sibling"
        );
        assert!(TcpListener::bind(selected.addresses()[0]).is_err());
        let mut altered = record.clone();
        altered.selection.as_mut().unwrap()[0].set_port(port);
        assert!(altered.valid().is_err());
        let mut previous = receipt.clone();
        previous.version = 2;
        previous.directories = None;
        previous.binding = previous.commitment().unwrap();
        previous.reserve().unwrap();
        previous.valid().unwrap();
        let old_bytes = serde_json::to_value(&previous).unwrap();
        assert!(old_bytes.get("directories").is_none());
        let decoded: Record = serde_json::from_value(old_bytes.clone()).unwrap();
        decoded.valid().unwrap();
        f.workspace
            .commit(
                f.workspace.generation().unwrap(),
                vec![Change::put(DOCUMENT, old_bytes)],
            )
            .unwrap();
        let error = Inspection::open(&f.workspace, &f.base)
            .err()
            .expect("v2 gained recorded-directory authority");
        assert!(format!("{error:#}").contains("recorded directory inspection unavailable"));
        drop(selected);
        drop(preferred);
    }
    #[test]
    fn native_intent_and_first_receipt_are_atomic_without_normal_runtime_adoption() {
        let mut f = Fixture::new();
        let row = f.prepared();
        assert_eq!(f.workspace.snapshot().unwrap().minimum_reader_version(), 3);
        assert!(serde_json::from_value::<Saved>(f.workspace.read(KEY).unwrap().unwrap()).is_err());
        assert!(
            !serde_json::to_string(&row)
                .unwrap()
                .contains("ledger-private-content-canary")
        );
        assert!(complete(&mut f.workspace, &row, &mut f.stage, &f.base, || Ok(())).is_err());
        publish(&f.workspace, &row, &mut f.stage, &f.base, || Ok(())).unwrap();
        let committed = complete(&mut f.workspace, &row, &mut f.stage, &f.base, || Ok(())).unwrap();
        assert!(committed.phase == Phase::Committed);
        assert_eq!(
            serde_json::to_vec(&committed).unwrap().len(),
            serde_json::to_vec(&row).unwrap().len()
        );
        assert_eq!(
            fs::read(f.base.join(&row.target).join("settings/port")).unwrap(),
            b"46217"
        );
        assert!(complete(&mut f.workspace, &row, &mut f.stage, &f.base, || Ok(())).is_err());
        let claim = f.claim();
        assert!(
            prepare(&mut f.workspace, claim, &mut f.stage, &f.base, || panic!(
                "occupied receipt consumed authority"
            ))
            .is_err()
        );
        drop(f.workspace);
        let reopened = Workspace::open_existing_development_reconciliation(&f.work).unwrap();
        assert!(load(&reopened).unwrap().unwrap().phase == Phase::Committed);
        assert!(serde_json::from_value::<Saved>(reopened.read(KEY).unwrap().unwrap()).is_err());
        drop(reopened);
        let before = image(f.root.path());
        let refused = Runtime::open(
            &f.work,
            &f.root.path().join("catalog"),
            &std::env::current_exe().unwrap(),
        )
        .err()
        .expect("normal Runtime adopted a development writer marker");
        assert!(format!("{refused:#}").contains("unsupported"));
        assert!(image(f.root.path()) == before);
        f.root.evidence("committed");
    }
    #[test]
    fn native_journal_interruption_reopens_prepared_without_selecting_or_replaying() {
        let mut f = Fixture::new();
        let claim = f.claim();
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = prepare_observed(
                &mut f.workspace,
                claim,
                &mut f.stage,
                &f.base,
                || Ok(()),
                |phase| {
                    if phase == lasso_state::CommitPhase::Published {
                        panic!("controlled durable intent interruption");
                    }
                },
            );
        }));
        assert!(failure.is_err());
        drop(f.workspace);
        let reopened = Workspace::open_existing_development_reconciliation(&f.work).unwrap();
        let row = load(&reopened).unwrap().unwrap();
        assert!(row.phase == Phase::Prepared);
        assert!(!f.base.join(&row.target).exists());
        assert!(
            reopened.read(KEY).unwrap().unwrap()["data_paths"]
                .as_object()
                .unwrap()
                .is_empty()
        );
        f.root.evidence("prepared-recovered");
    }
    #[test]
    fn authority_and_expiry_refusals_leave_no_native_intent_or_selection() {
        for expire in [false, true] {
            let mut f = Fixture::new();
            let before = f.workspace.snapshot().unwrap();
            let mut claim = f.claim();
            if expire {
                claim.expires_at = (Utc::now() - chrono::Duration::seconds(1))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            }
            assert!(
                prepare(&mut f.workspace, claim, &mut f.stage, &f.base, || {
                    if expire {
                        Ok(())
                    } else {
                        bail!("controlled authority refusal")
                    }
                })
                .is_err()
            );
            assert!(f.workspace.snapshot().unwrap() == before);
            assert!(!f.stage.ambiguous());
        }
        let mut f = Fixture::new();
        let row = f.prepared();
        assert!(
            publish(&f.workspace, &row, &mut f.stage, &f.base, || bail!(
                "controlled late authority refusal"
            ))
            .is_err()
        );
        assert!(!f.base.join(&row.target).exists());
        publish(&f.workspace, &row, &mut f.stage, &f.base, || Ok(())).unwrap();
        assert!(
            complete(&mut f.workspace, &row, &mut f.stage, &f.base, || bail!(
                "controlled post-publication authority refusal"
            ))
            .is_err()
        );
        assert!(load(&f.workspace).unwrap().unwrap().phase == Phase::Prepared);
        assert!(
            f.workspace.read(KEY).unwrap().unwrap()["data_paths"]
                .as_object()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn total_native_quota_is_reserved_before_intent_and_authority() {
        let mut f = Fixture::new();
        let overhead = serde_json::to_vec(&f.workspace.snapshot().unwrap())
            .unwrap()
            .len();
        f.workspace
            .commit(
                f.workspace.generation().unwrap(),
                vec![Change::put(
                    "other-owned-document",
                    json!(
                        (0..(lasso_state::MAX_NATIVE_BYTES - overhead - 512).div_ceil(4096))
                            .map(|index| "x".repeat(4096.min(
                                lasso_state::MAX_NATIVE_BYTES - overhead - 512 - index * 4096
                            )))
                            .collect::<Vec<_>>()
                    ),
                )],
            )
            .unwrap();
        let before = f.workspace.snapshot().unwrap();
        let claim = f.claim();
        assert!(
            prepare(&mut f.workspace, claim, &mut f.stage, &f.base, || panic!(
                "quota refusal consumed authority"
            ))
            .is_err()
        );
        assert!(f.workspace.snapshot().unwrap() == before);
    }
    #[test]
    fn changed_namespace_or_stored_facts_never_grant_selection() {
        let mut f = Fixture::new();
        let row = f.prepared();
        let held = f.root.path().join("held-generations");
        fs::rename(&f.base, &held).unwrap();
        fs::create_dir(&f.base).unwrap();
        fs::set_permissions(&f.base, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            publish(&f.workspace, &row, &mut f.stage, &f.base, || panic!(
                "changed namespace consumed authority"
            ))
            .is_err()
        );
        assert!(!held.join(&row.target).exists());
        let mut value = serde_json::to_value(&row).unwrap();
        value["files"][0]["sha256"] = json!("f".repeat(64));
        f.workspace
            .commit(
                f.workspace.generation().unwrap(),
                vec![Change::put(DOCUMENT, value)],
            )
            .unwrap();
        assert!(load(&f.workspace).is_err());
        assert!(
            f.workspace.read(KEY).unwrap().unwrap()["data_paths"]
                .as_object()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn published_receipt_recovery_never_reexecutes_an_unknown_completion() {
        let mut f = Fixture::new();
        let row = f.prepared();
        publish(&f.workspace, &row, &mut f.stage, &f.base, || Ok(())).unwrap();
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = complete_observed(
                &mut f.workspace,
                &row,
                &mut f.stage,
                &f.base,
                || Ok(()),
                |phase| {
                    if phase == lasso_state::CommitPhase::Published {
                        panic!("controlled receipt acknowledgement loss");
                    }
                },
            );
        }));
        assert!(failed.is_err());
        drop(f.workspace);
        let mut reopened = Workspace::open_existing_development_reconciliation(&f.work).unwrap();
        assert!(load(&reopened).unwrap().unwrap().phase == Phase::Committed);
        assert!(
            complete(&mut reopened, &row, &mut f.stage, &f.base, || panic!(
                "unknown completion consumed authority"
            ))
            .is_err()
        );
        f.root.evidence("committed-recovered");
    }
    #[test]
    fn uncommitted_native_journal_rolls_back_without_a_writer_receipt() {
        let mut f = Fixture::new();
        let claim = f.claim();
        let before = f.workspace.snapshot().unwrap();
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = prepare_observed(
                &mut f.workspace,
                claim,
                &mut f.stage,
                &f.base,
                || Ok(()),
                |phase| {
                    if phase == lasso_state::CommitPhase::JournalSynced {
                        panic!("controlled uncommitted intent interruption");
                    }
                },
            );
        }));
        assert!(failed.is_err());
        drop(f.workspace);
        let reopened = Workspace::open_existing_development_reconciliation(&f.work).unwrap();
        assert!(load(&reopened).unwrap().is_none());
        assert!(reopened.snapshot().unwrap() == before);
        assert!(!f.stage.ambiguous());
    }
    #[test]
    fn actual_expiry_crossing_before_intent_keeps_the_original_snapshot() {
        let mut f = Fixture::new();
        let before = f.workspace.snapshot().unwrap();
        let mut claim = f.claim();
        claim.expires_at = (Utc::now() + chrono::Duration::seconds(2))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        assert!(claim.current());
        assert!(
            prepare(&mut f.workspace, claim, &mut f.stage, &f.base, || {
                std::thread::sleep(std::time::Duration::from_millis(2300));
                Ok(())
            })
            .is_err()
        );
        assert!(f.workspace.snapshot().unwrap() == before);
    }
    #[test]
    fn changed_files_links_workspace_and_padding_never_create_a_receipt() {
        let mut f = Fixture::new();
        let row = f.prepared();
        let path = f.base.join(&row.stage).join("settings/port");
        fs::write(&path, b"user edit").unwrap();
        assert!(
            publish(&f.workspace, &row, &mut f.stage, &f.base, || panic!(
                "changed file consumed authority"
            ))
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"user edit");
        assert!(!f.base.join(&row.target).exists());
        let mut padded = serde_json::to_value(&row).unwrap();
        padded["capacity"] = json!("x");
        f.workspace
            .commit(
                f.workspace.generation().unwrap(),
                vec![Change::put(DOCUMENT, padded)],
            )
            .unwrap();
        assert!(load(&f.workspace).is_err());
        let mut other = Fixture::new();
        let mut saved = f.workspace.read(KEY).unwrap().unwrap();
        saved[MARKER] = json!(1);
        other
            .workspace
            .commit_observed_with_minimum_reader(
                other.workspace.generation().unwrap(),
                vec![
                    Change::put(KEY, saved),
                    Change::put(DOCUMENT, serde_json::to_value(&row).unwrap()),
                ],
                3,
                |_| {},
            )
            .unwrap();
        assert!(load(&other.workspace).is_err());
        let mut missing = f.workspace.read(KEY).unwrap().unwrap();
        missing.as_object_mut().unwrap().remove(MARKER);
        f.workspace
            .commit(
                f.workspace.generation().unwrap(),
                vec![Change::put(KEY, missing)],
            )
            .unwrap();
        assert!(load(&f.workspace).is_err());
    }
}
