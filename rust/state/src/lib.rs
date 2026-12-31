//! Exclusive workspace custody and journaled native state (SPEC-2202 R1).
//!
//! The lease coordinates native callers only. TypeScript writers must be stopped
//! and reconciled by the migration owner before native mutation is admitted.
mod command_custody;
pub use command_custody::CommandCustody;
mod broker;
mod io;
mod json;
mod legacy;
mod native_guard;
pub use native_guard::{WorkerGuardLease, acquire_worker_guard};
mod native_instance;
pub use native_instance::{
    HttpContinuation, NativeInstance, native_catalog_id, native_lease_available,
    native_possession_message, read_native_instance,
};
#[cfg(all(test, target_os = "linux"))]
mod preview_observations;
mod runtime_logs;
pub use broker::BrokerRuntimePresence;
pub use broker::enrollment::{
    BrokerEnrollmentCandidate, BrokerSetupState, create_broker_workspace,
    create_broker_workspace_with, inspect_generated_broker_workspace,
    open_generated_broker_continuation, open_generated_broker_workspace,
};
pub use runtime_logs::RuntimeLogs;
#[cfg(windows)]
mod windows;
use cap_std::fs::Dir;
use fs2::FileExt;
pub use legacy::{Classification, Inspection, Policy, WORKSPACE_POLICIES};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_NATIVE_BYTES: usize = 256 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogPhase {
    Staged,
}
const SCHEMA: &str = "service-lasso.native-state.v1";
const FENCED_READER_VERSION: u32 = 2;
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("workspace lease is already held")]
    Busy,
    #[error("unsafe, redirected or replaced state path")]
    UnsafePath,
    #[error("state owner or write permissions are untrusted")]
    Owner,
    #[error("state exceeds quota")]
    Oversized,
    #[error("invalid or corrupt state")]
    Corrupt,
    #[error("unsupported schema")]
    Unsupported,
    #[error("stale generation: expected {expected}, actual {actual}")]
    Conflict { expected: u64, actual: u64 },
    #[error("generation exhausted")]
    Exhausted,
    #[error("Windows {operation} failed ({code})")]
    Windows { operation: &'static str, code: u32 },
    #[error("state IO: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    #[serde(rename = "schemaVersion")]
    schema_version: String,
    #[serde(
        default,
        rename = "minimumReaderVersion",
        deserialize_with = "deserialize_reader_requirement",
        skip_serializing_if = "Option::is_none"
    )]
    minimum_reader_version: Option<u32>,
    pub generation: u64,
    pub documents: BTreeMap<String, Value>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA.into(),
            minimum_reader_version: None,
            generation: 0,
            documents: BTreeMap::new(),
        }
    }
}

fn deserialize_reader_requirement<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<u32>, D::Error> {
    u32::deserialize(deserializer).map(Some)
}

impl Snapshot {
    /// Compatibility admission only; this never grants a document or process effect.
    pub fn minimum_reader_version(&self) -> u32 {
        self.minimum_reader_version.unwrap_or(1)
    }
}

#[derive(Debug, Clone)]
pub struct Change {
    pub key: String,
    /// `None` deletes a native document. Legacy files are never modified.
    pub value: Option<Value>,
}
impl Change {
    pub fn put(key: impl Into<String>, value: Value) -> Self {
        Self {
            key: key.into(),
            value: Some(value),
        }
    }
    pub fn delete(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    #[serde(rename = "schemaVersion")]
    schema: String,
    before: Snapshot,
    after: Snapshot,
}

/// An exclusive native workspace lease. Dropping it (including OS process death)
/// releases custody. The file is never unlinked, reclaimed by PID, or expired.
/// Serialize access through a mutex when sharing the owner across threads:
/// ```compile_fail
/// fn shared<T: Sync>() {}
/// shared::<lasso_state::Workspace>();
/// ```
pub struct Workspace {
    path: PathBuf,
    root: Dir,
    state: Dir,
    lease: std::fs::File,
    broker_native: Option<NativeInstance>,
    // Recovery mutates private files even on a read; require one serialized owner.
    _not_sync: std::marker::PhantomData<std::cell::Cell<()>>,
}

impl Workspace {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_mode(path.as_ref(), true, None)
    }
    /// Recover an existing native namespace; never creates or adopts one.
    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_mode(path.as_ref(), false, None)
    }
    /// Fence physical replacement before any namespace creation or recovery.
    pub fn open_bound(path: impl AsRef<Path>, expected_workspace: &str) -> Result<Self> {
        Self::open_mode(path.as_ref(), false, Some(expected_workspace))
    }
    fn open_mode(path: &Path, create: bool, expected: Option<&str>) -> Result<Self> {
        let workspace = Self::acquire(path, create, expected)?;
        workspace.recover()?;
        Ok(workspace)
    }
    /// Acquire the native lease before inspecting a guard-active lane. Such a
    /// lane must have a fully committed journal; no recovery is attempted.
    pub fn open_runtime(path: impl AsRef<Path>) -> Result<(Self, bool)> {
        let path = path.as_ref();
        let marker_path = path.join(".service-lasso/native-state/native-worker-guard-active");
        let hinted = match std::fs::symlink_metadata(marker_path) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(Error::Io(e)),
        };
        let locator_hinted = ["native-instance.json", "native-instance.pending.json"]
            .iter()
            .try_fold(false, |found, name| {
                match std::fs::symlink_metadata(path.join(".service-lasso").join(name)) {
                    Ok(_) => Ok(true),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(found),
                    Err(e) => Err(Error::Io(e)),
                }
            })?;
        let workspace = Self::acquire(path, !(hinted || locator_hinted), None)?;
        let active = workspace.worker_guard_marker()?;
        if active != hinted {
            return Err(Error::UnsafePath);
        }
        if active {
            workspace.ensure_committed()?;
        } else {
            if read_native_instance(path)?.is_some()
                || workspace.native_instance_pending()?
                || workspace
                    .current()?
                    .documents
                    .contains_key("native-worker-guard-v1")
            {
                return Err(Error::UnsafePath);
            }
            workspace.recover()?;
        }
        Ok((workspace, active))
    }
    fn ensure_committed(&self) -> Result<()> {
        for name in ["candidate.json", "journal.json", "accepted.tmp"] {
            if io::read(&self.state, name)?.is_some() {
                return Err(Error::Corrupt);
            }
        }
        let head = decode_snapshot(&io::read(&self.state, "state.json")?.ok_or(Error::Corrupt)?)?;
        let accepted =
            decode_snapshot(&io::read(&self.state, "accepted.json")?.ok_or(Error::Corrupt)?)?;
        if head != accepted {
            return Err(Error::Corrupt);
        }
        self.verify()
    }
    /// Inspect only an existing, fully committed generation while holding the
    /// normal exclusive lease. Never finish or discard an interrupted write.
    pub fn inspect_committed<T>(
        path: impl AsRef<Path>,
        inspect: impl FnOnce(&Snapshot) -> T,
    ) -> Result<T> {
        let ws = Self::acquire(path.as_ref(), false, None)?;
        for name in ["candidate.json", "journal.json", "accepted.tmp"] {
            if io::read(&ws.state, name)?.is_some() {
                return Err(Error::Corrupt);
            }
        }
        let head = decode_snapshot(&io::read(&ws.state, "state.json")?.ok_or(Error::Corrupt)?)?;
        let accepted =
            decode_snapshot(&io::read(&ws.state, "accepted.json")?.ok_or(Error::Corrupt)?)?;
        if head != accepted {
            return Err(Error::Corrupt);
        }
        let result = inspect(&head);
        ws.verify()?;
        Ok(result)
    }

    fn acquire(path: &Path, create: bool, expected: Option<&str>) -> Result<Self> {
        let path = path.to_path_buf();
        let root = io::root(&path)?;
        if expected
            .is_some_and(|id| native_instance::root_identity(&root).ok().as_deref() != Some(id))
        {
            return Err(Error::UnsafePath);
        }
        let service = io::child(&root, ".service-lasso", create)?;
        let state = io::child(&service, "native-state", create)?;
        let lease = if create {
            io::open(&state, "lease", true)?
        } else {
            io::open_existing_write(&state, "lease")?
        }
        .into_std();
        lease.try_lock_exclusive().map_err(|e| {
            if e.kind() == std::io::ErrorKind::WouldBlock
                || (e.raw_os_error().is_some()
                    && e.raw_os_error() == fs2::lock_contended_error().raw_os_error())
            {
                Error::Busy
            } else {
                Error::Io(e)
            }
        })?;
        let workspace = Self {
            path,
            root,
            state,
            lease,
            broker_native: None,
            _not_sync: std::marker::PhantomData,
        };
        workspace.verify()?;
        Ok(workspace)
    }

    fn verify(&self) -> Result<()> {
        let named_root = io::root(&self.path)?;
        let service = io::child(&named_root, ".service-lasso", false)?;
        let named_state = io::child(&service, "native-state", false)?;
        if !io::same(&self.root.dir_metadata()?, &named_root.dir_metadata()?)
            || !io::same(&self.state.dir_metadata()?, &named_state.dir_metadata()?)
        {
            return Err(Error::UnsafePath);
        }
        let named_lease = io::open(&self.state, "lease", false)?;
        if !io::same(
            &cap_std::fs::File::from_std(self.lease.try_clone()?).metadata()?,
            &named_lease.metadata()?,
        ) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }

    // Guarded and Broker admission inspect the current bytes without recovery.
    fn current(&self) -> Result<Snapshot> {
        match io::read(&self.state, "state.json")? {
            Some(bytes) => decode_snapshot(&bytes),
            None => Ok(Snapshot::default()),
        }
    }

    /// Reopen recovery never rolls back an accepted generation. A fully staged
    /// but unpublished generation is discarded. Ambiguous/corrupt journals block.
    pub fn recover(&self) -> Result<()> {
        self.recovered_head().map(|_| ())
    }

    // Keep the validated bytes local to one recovery. Never cache across
    // operations or use length, timestamp or generation as identity.
    fn recovered_head(&self) -> Result<(Option<Vec<u8>>, Snapshot)> {
        self.verify()?;
        let raw = io::read(&self.state, "state.json")?;
        let head = raw
            .as_deref()
            .map(decode_snapshot)
            .transpose()?
            .unwrap_or_default();
        let receipt = io::read(&self.state, "accepted.json")?;
        let independent;
        let accepted = if raw == receipt {
            &head
        } else {
            independent = receipt
                .as_deref()
                .map(decode_snapshot)
                .transpose()?
                .unwrap_or_default();
            &independent
        };
        if let Some(bytes) = io::read(&self.state, "journal.json")? {
            let value = json::parse_journal(&bytes)?;
            let journal: Journal = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
            validate_snapshot(&journal.before)?;
            validate_snapshot(&journal.after)?;
            validate_reader_transition(&journal.before, &journal.after)?;
            if journal.schema != "service-lasso.native-journal.v1"
                || journal.before.generation.checked_add(1) != Some(journal.after.generation)
            {
                return Err(Error::Corrupt);
            }
            if head != journal.before && head != journal.after {
                return Err(Error::Corrupt);
            }
            if accepted != &journal.before && accepted != &head {
                return Err(Error::Corrupt);
            }
            self.accept(&head)?;
            // A published head is the commit point, including death before cleanup.
            io::remove(&self.state, "candidate.json")?;
            io::remove(&self.state, "journal.json")?;
        } else {
            if accepted != &head {
                return Err(Error::Corrupt);
            }
            io::remove(&self.state, "accepted.tmp")?;
            if io::read(&self.state, "candidate.json")?.is_some() {
                // Pre-journal candidates are never authoritative.
                io::remove(&self.state, "candidate.json")?;
            }
        }
        Ok((raw, head))
    }

    fn accept(&self, head: &Snapshot) -> Result<()> {
        self.accept_observed(head, || {})
    }

    fn accept_observed(&self, head: &Snapshot, staged: impl FnOnce()) -> Result<()> {
        io::remove(&self.state, "accepted.tmp")?;
        let bytes = serde_json::to_vec(head).map_err(|_| Error::Corrupt)?;
        io::write_new(&self.state, "accepted.tmp", &bytes)?;
        staged();
        self.state
            .rename("accepted.tmp", &self.state, "accepted.json")?;
        io::sync_dir(&self.state)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.snapshot_with_final_read(|| {})
    }

    fn snapshot_with_final_read(&self, before_final_read: impl FnOnce()) -> Result<Snapshot> {
        let (raw, head) = self.recovered_head()?;
        before_final_read();
        if io::read(&self.state, "state.json")? != raw {
            return Err(Error::Corrupt);
        }
        Ok(head)
    }
    pub fn generation(&self) -> Result<u64> {
        Ok(self.snapshot()?.generation)
    }
    pub fn read(&self, key: &str) -> Result<Option<Value>> {
        if !io::safe_name(key) {
            return Err(Error::UnsafePath);
        }
        Ok(self.snapshot()?.documents.get(key).cloned())
    }

    /// Atomically commits the complete native document set. Readers and writers
    /// require the same exclusive lease, so no partially published set is visible.
    pub fn commit(&mut self, expected_generation: u64, changes: Vec<Change>) -> Result<u64> {
        self.commit_observed(expected_generation, changes, |_| {})
    }

    /// A synchronous observation seam for deterministic external process-kill
    /// tests. The observer receives only phase names; it cannot alter IO results.
    pub fn commit_observed(
        &mut self,
        expected_generation: u64,
        changes: Vec<Change>,
        observe: impl FnMut(CommitPhase),
    ) -> Result<u64> {
        self.commit_with_reader(expected_generation, changes, None, observe, || {})
    }

    /// An additional synchronous test seam after the accepted receipt is staged.
    /// Existing commit observers retain their original phase sequence.
    pub fn commit_observed_receipt_staged(
        &mut self,
        expected_generation: u64,
        changes: Vec<Change>,
        staged: impl FnOnce(),
    ) -> Result<u64> {
        self.commit_with_reader(expected_generation, changes, None, |_| {}, staged)
    }

    /// Explicitly adopts the closed reader fence. Ordinary writes preserve it;
    /// no default workspace or default commit silently opts in.
    pub fn commit_observed_with_minimum_reader(
        &mut self,
        expected_generation: u64,
        changes: Vec<Change>,
        minimum_reader: u32,
        observe: impl FnMut(CommitPhase),
    ) -> Result<u64> {
        if minimum_reader != FENCED_READER_VERSION {
            return Err(Error::Unsupported);
        }
        self.commit_with_reader(
            expected_generation,
            changes,
            Some(minimum_reader),
            observe,
            || {},
        )
    }

    fn commit_with_reader(
        &mut self,
        expected_generation: u64,
        changes: Vec<Change>,
        minimum_reader: Option<u32>,
        mut observe: impl FnMut(CommitPhase),
        receipt_staged: impl FnOnce(),
    ) -> Result<u64> {
        let before = self.snapshot()?;
        if expected_generation != before.generation {
            return Err(Error::Conflict {
                expected: expected_generation,
                actual: before.generation,
            });
        }
        let mut after = before.clone();
        if let Some(minimum) = minimum_reader {
            after.minimum_reader_version = Some(minimum);
        }
        after.generation = before.generation.checked_add(1).ok_or(Error::Exhausted)?;
        let mut seen = std::collections::BTreeSet::new();
        for change in changes {
            if !io::safe_name(&change.key) || !seen.insert(change.key.clone()) {
                return Err(Error::UnsafePath);
            }
            match change.value {
                Some(value) => {
                    after.documents.insert(change.key, value);
                }
                None => {
                    after.documents.remove(&change.key);
                }
            }
        }
        validate_snapshot(&after)?;
        validate_reader_transition(&before, &after)?;
        let candidate = serde_json::to_vec(&after).map_err(|_| Error::Corrupt)?;
        let journal = Journal {
            schema: "service-lasso.native-journal.v1".into(),
            before,
            after: after.clone(),
        };
        let bytes = serde_json::to_vec(&journal).map_err(|_| Error::Corrupt)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::Oversized);
        }
        #[cfg(target_os = "linux")]
        {
            // The pre-journal candidate slot is already non-authoritative to
            // old readers. Stage the complete journal there before publishing.
            io::write_new(&self.state, "candidate.json", &bytes)?;
            observe(CommitPhase::CandidateSynced);
            self.verify()?;
            io::publish_journal(&self.state)?;
            observe(CommitPhase::JournalSynced);
            io::write_new(&self.state, "candidate.json", &candidate)?;
            observe(CommitPhase::CandidateRestaged);
        }
        #[cfg(windows)]
        {
            let staged = io::stage_journal(&self.state, &bytes, || {
                observe(CommitPhase::CandidatePartial)
            })?;
            observe(CommitPhase::CandidateSynced);
            self.verify()?;
            io::publish_held_journal(&self.state, &staged)?;
            drop(staged);
            observe(CommitPhase::JournalSynced);
            io::write_new(&self.state, "candidate.json", &candidate)?;
            observe(CommitPhase::CandidateRestaged);
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            io::write_new(&self.state, "candidate.json", &candidate)?;
            observe(CommitPhase::CandidateSynced);
            io::write_new(&self.state, "journal.json", &bytes)?;
            observe(CommitPhase::JournalSynced);
        }
        self.verify()?;
        self.state
            .rename("candidate.json", &self.state, "state.json")?;
        io::sync_dir(&self.state)?;
        observe(CommitPhase::Published);
        self.accept_observed(&after, receipt_staged)?;
        observe(CommitPhase::Accepted);
        io::remove(&self.state, "journal.json")?;
        observe(CommitPhase::Cleaned);
        Ok(after.generation)
    }

    /// Redacted fixed-path reference Broker runtime identity/store inspection.
    /// Errors must never be interpreted as a fresh workspace.
    pub fn broker_runtime_presence(&self) -> Result<BrokerRuntimePresence> {
        broker::inspect(self)
    }

    /// Read-only inspection of existing Service Lasso formats; never adopts processes.
    pub fn inspect(&self, policy: &Policy) -> Inspection {
        legacy::inspect(self, policy)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitPhase {
    /// Windows journal staging has written a prefix but not yet flushed it.
    #[cfg(windows)]
    CandidatePartial,
    CandidateRestaged,
    CandidateSynced,
    JournalSynced,
    Published,
    Accepted,
    Cleaned,
}

fn decode_snapshot(bytes: &[u8]) -> Result<Snapshot> {
    let value = json::parse(bytes, MAX_NATIVE_BYTES, 256)?;
    let snapshot: Snapshot = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
    validate_snapshot(&snapshot)?;
    Ok(snapshot)
}
fn validate_snapshot(snapshot: &Snapshot) -> Result<()> {
    if snapshot
        .minimum_reader_version
        .is_some_and(|v| v != FENCED_READER_VERSION)
    {
        return Err(Error::Unsupported);
    }
    if snapshot.schema_version != SCHEMA {
        return Err(Error::Unsupported);
    }
    if snapshot.documents.len() > 128 || snapshot.documents.keys().any(|key| !io::safe_name(key)) {
        return Err(Error::Corrupt);
    }
    let bytes = serde_json::to_vec(snapshot).map_err(|_| Error::Corrupt)?;
    json::parse(&bytes, MAX_NATIVE_BYTES, 256)?;
    Ok(())
}

fn validate_reader_transition(before: &Snapshot, after: &Snapshot) -> Result<()> {
    if after.minimum_reader_version() < before.minimum_reader_version() {
        return Err(Error::Corrupt);
    }
    Ok(())
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.lease);
    }
}

/// Bounded, duplicate-rejecting JSON decoder for native manifest consumers.
/// Limits: 4 MiB input, depth 32, 256 keys/object, 4096 items/array,
/// 4096 characters/key, 1 MiB characters/string. Does not validate a manifest
/// schema or authorize any command. Native state retains its stricter quotas.
pub fn decode_bounded_json(bytes: &[u8]) -> Result<Value> {
    json::parse_manifest(bytes)
}

/// Exclusively creates the final directory component with current-user ownership
/// and private permissions, then acquires its lease. Existing directories are
/// never adopted or modified. Parent components must be physical directories.
pub fn create_private_workspace(path: impl AsRef<Path>) -> Result<Workspace> {
    io::create_private(path.as_ref())?;
    Workspace::open(path)
}

// These operations are deliberately limited to a declared catalog member.
// They are used only while the dedicated catalog's Workspace lease is held.
impl Workspace {
    pub fn catalog_marker(&self, create: bool) -> Result<()> {
        self.verify()?;
        const NAME: &str = ".native-writable-catalog";
        const CONTENT: &[u8] = b"service-lasso.writable-catalog.v1\n";
        if create {
            io::write_new(&self.root, NAME, CONTENT)?;
        }
        if io::read(&self.root, NAME)?.as_deref() != Some(CONTENT) {
            return Err(Error::Corrupt);
        }
        self.verify()
    }
    fn catalog_directory(&self, id: &str, create: bool) -> Result<Dir> {
        let name = id.strip_prefix('@').unwrap_or(id);
        if !io::safe_name(name) || id.len() > 128 || name.contains('@') {
            return Err(Error::UnsafePath);
        }
        self.verify()?;
        io::child(&self.root, id, create)
    }
    fn catalog_identity(&self, id: &str, held: &Dir) -> Result<()> {
        self.verify()?;
        let named = self.catalog_directory(id, false)?;
        if !io::same(&held.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
    pub fn catalog_create(&self, id: &str, bytes: &[u8]) -> Result<()> {
        let directory = self.catalog_directory(id, true)?;
        io::write_new(&directory, "service.json", bytes)?;
        self.catalog_identity(id, &directory)
    }
    pub fn catalog_read(&self, id: &str) -> Result<Vec<u8>> {
        let directory = self.catalog_directory(id, false)?;
        let bytes = io::read(&directory, "service.json")?.ok_or(Error::Corrupt)?;
        self.catalog_identity(id, &directory)?;
        Ok(bytes)
    }
    pub fn catalog_publish(&self, id: &str, expected: &str, bytes: &[u8]) -> Result<()> {
        self.catalog_publish_observed(id, expected, bytes, |_| {})
    }
    pub fn catalog_publish_observed(
        &self,
        id: &str,
        expected: &str,
        bytes: &[u8],
        mut observe: impl FnMut(CatalogPhase),
    ) -> Result<()> {
        use sha2::{Digest, Sha256};
        let directory = self.catalog_directory(id, false)?;
        let prior = io::read(&directory, "service.json")?.ok_or(Error::Corrupt)?;
        if format!("{:x}", Sha256::digest(&prior)) != expected {
            return Err(Error::Corrupt);
        }
        match io::read(&directory, "service.pending.json")? {
            Some(prior) if prior != bytes => return Err(Error::Corrupt),
            Some(_) => (),
            None => io::write_new(&directory, "service.pending.json", bytes)?,
        }
        observe(CatalogPhase::Staged);
        self.catalog_identity(id, &directory)?;
        directory.rename("service.pending.json", &directory, "service.json")?;
        io::sync_dir(&directory)?;
        if io::read(&directory, "service.json")?.as_deref() != Some(bytes) {
            return Err(Error::Corrupt);
        }
        self.catalog_identity(id, &directory)
    }
    pub fn catalog_abort_stage(&self, id: &str, expected: &[u8]) -> Result<()> {
        let directory = self.catalog_directory(id, false)?;
        if let Some(bytes) = io::read(&directory, "service.pending.json")? {
            if bytes != expected {
                return Err(Error::Corrupt);
            }
            io::remove(&directory, "service.pending.json")?;
        }
        self.catalog_identity(id, &directory)
    }
}

impl Workspace {
    /// Stage immutable content before publishing its digest in a workspace commit.
    /// An abandoned write never becomes part of the authoritative chain.
    pub fn stage_audit(&self, bytes: &[u8]) -> Result<String> {
        use sha2::{Digest, Sha256};
        self.verify()?;
        if bytes.is_empty() || bytes.len() > MAX_NATIVE_BYTES {
            return Err(Error::Oversized);
        }
        let digest = format!("{:x}", Sha256::digest(bytes));
        let name = format!("audit-{digest}.jsonl");
        match io::read(&self.state, &name)? {
            Some(existing) if existing != bytes => return Err(Error::Corrupt),
            Some(_) => io::sync_dir(&self.state)?,
            None => io::write_new(&self.state, &name, bytes)?,
        }
        self.verify()?;
        Ok(digest)
    }
    pub fn read_audit(&self, digest: &str) -> Result<Vec<u8>> {
        use sha2::{Digest, Sha256};
        self.verify()?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Corrupt);
        }
        let bytes =
            io::read(&self.state, &format!("audit-{digest}.jsonl"))?.ok_or(Error::Corrupt)?;
        if bytes.len() > MAX_NATIVE_BYTES || format!("{:x}", Sha256::digest(&bytes)) != digest {
            return Err(Error::Corrupt);
        }
        Ok(bytes)
    }
}

impl Workspace {
    /// Caller commits the returned digest in the same generation as active-record removal.
    pub fn stage_receipts(&self, bytes: &[u8]) -> Result<String> {
        use sha2::{Digest, Sha256};
        self.verify()?;
        if bytes.is_empty() || bytes.len() > MAX_NATIVE_BYTES {
            return Err(Error::Oversized);
        }
        let id = format!("{:x}", Sha256::digest(bytes));
        let name = format!("receipts-{id}.json");
        match io::read(&self.state, &name)? {
            Some(b) if b != bytes => return Err(Error::Corrupt),
            Some(_) => io::sync_dir(&self.state)?,
            None => io::write_new(&self.state, &name, bytes)?,
        }
        self.verify()?;
        Ok(id)
    }
    pub fn read_receipts(&self, id: &str) -> Result<Vec<u8>> {
        use sha2::{Digest, Sha256};
        self.verify()?;
        if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Corrupt);
        }
        let bytes = io::read(&self.state, &format!("receipts-{id}.json"))?.ok_or(Error::Corrupt)?;
        if bytes.len() > MAX_NATIVE_BYTES || format!("{:x}", Sha256::digest(&bytes)) != id {
            return Err(Error::Corrupt);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod final_read_tests {
    use super::*;

    #[test]
    fn changed_state_between_recovery_and_final_read_refuses_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let private = root.path().join("workspace");
        let mut workspace = create_private_workspace(&private).unwrap();
        workspace
            .commit(0, vec![Change::put("entry", serde_json::json!("before"))])
            .unwrap();
        let state = private.join(".service-lasso/native-state/state.json");
        let original = std::fs::read(&state).unwrap();
        let mut changed = original.clone();
        changed.push(b' ');
        let result =
            workspace.snapshot_with_final_read(|| std::fs::write(&state, &changed).unwrap());
        assert!(matches!(result, Err(Error::Corrupt)));
        assert_eq!(std::fs::read(&state).unwrap(), changed);
        std::fs::write(&state, &original).unwrap();
        assert_eq!(
            workspace.read("entry").unwrap(),
            Some(serde_json::json!("before"))
        );
    }
}
