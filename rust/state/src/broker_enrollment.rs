//! Explicit generated-root authority; metadata is never adoption authority.
//! This is a child of `broker`, keeping protected fields inside the state crate.
use super::{Credentials, inspect_bound, root_enrollment_commitment, validate};
use crate::{Change, Error, Result, Workspace, io, json};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

const KEY: &str = "broker-enrollment";
const SCHEMA: &str = "service-lasso.generated-broker-workspace.v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    schema: String,
    root: String,
    metadata: Option<String>,
    #[serde(default)]
    initial: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrokerSetupState {
    Fresh,
    Initialized,
}

/// A supervisor-only pending enrollment, without serializable or inspectable
/// secrets. Call `confirm` only after a successful genuine private Broker probe
/// using the exact supplied target/token. Failure must drop this candidate.
pub struct BrokerEnrollmentCandidate {
    revision: u64,
    root: String,
    metadata: String,
}
impl BrokerEnrollmentCandidate {
    pub fn confirm(self, workspace: &mut Workspace) -> Result<()> {
        let record = record(workspace)?;
        initial_snapshot(workspace, &record)?;
        let (presence, binding) = inspect_bound(workspace)?;
        if record.metadata.is_some()
            || record.root != self.root
            || !presence.credentials_present
            || !presence.protected_store_present
            || binding.map(|b| b.enrollment_commitment()).as_ref() != Some(&self.metadata)
        {
            return Err(Error::Corrupt);
        }
        inventory(workspace)?;
        let value = serde_json::to_value(Enrollment {
            metadata: Some(self.metadata),
            ..record
        })
        .map_err(|_| Error::Corrupt)?;
        workspace.commit(self.revision, vec![Change::put(KEY, value)])?;
        Ok(())
    }
}

/// Create a new private root only. Existing directories are never enrolled.
pub fn create_broker_workspace(path: impl AsRef<Path>) -> Result<Workspace> {
    create_broker_workspace_with(path, |_| Ok(vec![]))
}

/// New-root-only first-vector initialization. Trusted Core factories inspect the
/// same generation-zero lease; no partial producer or origin is committed if
/// either factory fails. Existing directories can never enter this callback.
pub fn create_broker_workspace_with(
    path: impl AsRef<Path>,
    initialize: impl FnOnce(&Workspace) -> Result<Vec<Change>>,
) -> Result<Workspace> {
    let mut workspace = crate::create_private_workspace(path)?;
    let root = root_enrollment_commitment(&workspace)?;
    let mut changes = initialize(&workspace)?;
    let before = workspace.snapshot()?;
    if before.generation != 0 || !before.documents.is_empty() {
        return Err(Error::Corrupt);
    }
    inventory(&workspace)?;
    let (presence, _) = inspect_bound(&workspace)?;
    if presence.credentials_present || presence.protected_store_present {
        return Err(Error::Corrupt);
    }
    let mut initial = BTreeMap::new();
    for change in &changes {
        if !matches!(
            change.key.as_str(),
            "operator-inbox-v1" | "service-metrics-v1"
        ) || initial
            .insert(
                change.key.clone(),
                commitment(change.value.as_ref().ok_or(Error::Corrupt)?)?,
            )
            .is_some()
        {
            return Err(Error::Corrupt);
        }
    }
    if !initial.is_empty() && initial.len() != 2 {
        return Err(Error::Corrupt);
    }
    let record = Enrollment {
        schema: SCHEMA.into(),
        root,
        metadata: None,
        initial,
    };
    changes.push(Change::put(
        KEY,
        serde_json::to_value(record).map_err(|_| Error::Corrupt)?,
    ));
    workspace.commit(0, changes)?;
    Ok(workspace)
}

fn commitment(value: &serde_json::Value) -> Result<String> {
    fn canonical(value: &serde_json::Value) -> Result<serde_json::Value> {
        match value {
            serde_json::Value::Object(values) => serde_json::to_value(
                values
                    .iter()
                    .map(|(key, value)| Ok((key.clone(), canonical(value)?)))
                    .collect::<Result<BTreeMap<_, _>>>()?,
            )
            .map_err(|_| Error::Corrupt),
            serde_json::Value::Array(values) => Ok(serde_json::Value::Array(
                values.iter().map(canonical).collect::<Result<Vec<_>>>()?,
            )),
            _ => Ok(value.clone()),
        }
    }
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&canonical(value)?).map_err(|_| Error::Corrupt)?)
    ))
}
fn initial_snapshot(workspace: &Workspace, record: &Enrollment) -> Result<crate::Snapshot> {
    let snapshot = workspace.snapshot()?;
    let generation = if record.metadata.is_some() { 2 } else { 1 };
    if snapshot.generation != generation || snapshot.documents.len() != record.initial.len() + 1 {
        return Err(Error::Corrupt);
    }
    for (key, expected) in &record.initial {
        if commitment(snapshot.documents.get(key).ok_or(Error::Corrupt)?)? != *expected {
            return Err(Error::Corrupt);
        }
    }
    Ok(snapshot)
}

/// Open only an already-generated root, using existing custody files. Validate
/// origin before journal recovery can change anything; this never creates native
/// state in an unadmitted reference workspace.
pub fn open_generated_broker_workspace(path: impl AsRef<Path>) -> Result<Workspace> {
    use fs2::FileExt;
    let path = path.as_ref().to_path_buf();
    let root = io::root(&path)?;
    let service = io::child(&root, ".service-lasso", false)?;
    let state = io::child(&service, "native-state", false)?;
    let lease = io::open(&state, "lease", false)?.into_std();
    lease.try_lock_exclusive().map_err(|error| {
        if error.kind() == std::io::ErrorKind::WouldBlock
            || error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
        {
            Error::Busy
        } else {
            Error::Io(error)
        }
    })?;
    let workspace = Workspace {
        path,
        root,
        state,
        lease,
        broker_native: None,
        _not_sync: std::marker::PhantomData,
    };
    let value = workspace
        .current()?
        .documents
        .get(KEY)
        .cloned()
        .ok_or(Error::Unsupported)?;
    let origin: Enrollment = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
    if origin.schema != SCHEMA || origin.root != root_enrollment_commitment(&workspace)? {
        return Err(Error::Corrupt);
    }
    inventory(&workspace)?;
    workspace.recover()?;
    record(&workspace)?;
    Ok(workspace)
}

/// Inspect a committed generated Broker lane under its existing lease without recovery.
pub fn inspect_generated_broker_workspace(path: impl AsRef<Path>) -> Result<Workspace> {
    let workspace = Workspace::acquire(path.as_ref(), false, None)?;
    if workspace.worker_guard_marker()? {
        return Err(Error::UnsafePath);
    }
    workspace.ensure_committed()?;
    let value = workspace
        .current()?
        .documents
        .get(KEY)
        .cloned()
        .ok_or(Error::Unsupported)?;
    let origin: Enrollment = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
    if origin.schema != SCHEMA || origin.root != root_enrollment_commitment(&workspace)? {
        return Err(Error::Corrupt);
    }
    inventory(&workspace)?;
    record(&workspace)?;
    Ok(workspace)
}

/// Resume only an exact retained supervised locator in an enrolled Broker lane.
/// The continuation acquires the existing lease and rejects journal recovery.
pub fn open_generated_broker_continuation(
    path: impl AsRef<Path>,
    services: &Path,
    proof: &crate::HttpContinuation,
) -> Result<Workspace> {
    let mut workspace = proof.acquire(path.as_ref(), services)?;
    proof.bind_broker_native(&mut workspace, services)?;
    let value = workspace
        .current()?
        .documents
        .get(KEY)
        .cloned()
        .ok_or(Error::Unsupported)?;
    let origin: Enrollment = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
    if origin.schema != SCHEMA || origin.root != root_enrollment_commitment(&workspace)? {
        return Err(Error::Corrupt);
    }
    inventory(&workspace)?;
    record(&workspace)?;
    proof.recheck(&workspace, services)?;
    Ok(workspace)
}

fn record(workspace: &Workspace) -> Result<Enrollment> {
    let value = workspace.read(KEY)?.ok_or(Error::Unsupported)?;
    let record: Enrollment = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
    if record.schema != SCHEMA
        || record.root != root_enrollment_commitment(workspace)?
        || (!record.initial.is_empty()
            && (record.initial.len() != 2
                || !record.initial.contains_key("operator-inbox-v1")
                || !record.initial.contains_key("service-metrics-v1")))
        || record.initial.values().any(|value| {
            value.len() != 64
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
    {
        return Err(Error::Corrupt);
    }
    Ok(record)
}

fn inventory(workspace: &Workspace) -> Result<()> {
    workspace.verify()?;
    for entry in workspace.root.entries()? {
        if entry?.file_name() != ".service-lasso" {
            return Err(Error::UnsafePath);
        }
    }
    let service = io::child(&workspace.root, ".service-lasso", false)?;
    for entry in service.entries()? {
        let name = entry?.file_name();
        if name != "native-state"
            && name != "secretsbroker"
            && (name != "native-instance.json" || workspace.broker_native.is_none())
        {
            return Err(Error::UnsafePath);
        }
    }
    if let Some(expected) = &workspace.broker_native
        && (crate::read_native_instance(&workspace.path)?.as_ref() != Some(expected)
            || workspace.native_instance_pending()?)
    {
        return Err(Error::UnsafePath);
    }
    match io::child(&service, "secretsbroker", false) {
        Ok(broker) => {
            for entry in broker.entries()? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_str().ok_or(Error::UnsafePath)?;
                if ![
                    "runtime-credentials.json",
                    "store.json",
                    "audit.jsonl",
                    // Fixed sidecars emitted by the pinned genuine Broker.
                    "audit.jsonl.lock",
                    "audit-events.jsonl",
                    "events.jsonl",
                    "master-key-wrapper.json",
                ]
                .contains(&name)
                {
                    return Err(Error::UnsafePath);
                }
                // Validate no-follow, current owner, private regular files even
                // for non-readiness auxiliary records. Never read their contents.
                let file = io::open(&broker, name, false)?.into_std();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if file.metadata()?.mode() & 0o077 != 0 {
                        return Err(Error::Owner);
                    }
                }
                #[cfg(windows)]
                crate::windows::validate_private(&file)?;
            }
        }
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    workspace.verify()
}

impl Workspace {
    /// Validates explicit generated-root authority and current protected metadata.
    /// Availability/locked status is separate and cannot make an existing store fresh.
    pub fn broker_setup_state(&self) -> Result<BrokerSetupState> {
        let record = record(self)?;
        inventory(self)?;
        if record.metadata.is_none() {
            initial_snapshot(self, &record)?;
        }
        let (presence, binding) = inspect_bound(self)?;
        match (
            presence.credentials_present,
            presence.protected_store_present,
            record.metadata,
            binding,
        ) {
            (false, false, None, None) => Ok(BrokerSetupState::Fresh),
            (true, true, Some(expected), Some(actual))
                if expected == actual.enrollment_commitment() =>
            {
                Ok(BrokerSetupState::Initialized)
            }
            _ => Err(Error::Corrupt),
        }
    }

    /// Proves the exact first producer snapshots before any lifecycle write,
    /// optionally after the single genuine Broker enrollment commit. A matching
    /// key set or a leftover marker alone cannot establish pristine history.
    pub fn broker_initial_snapshot_intact(&self) -> Result<()> {
        let record = record(self)?;
        inventory(self)?;
        initial_snapshot(self, &record)?;
        Ok(())
    }

    /// Revalidates private runtime inputs against existing explicit enrollment.
    /// Returns no credential/capability and neither contacts the peer nor writes
    /// authority. The consumer must independently prove live peer availability.
    pub fn verify_broker_runtime_probe(&self, target: &str, token: &str) -> Result<()> {
        if self.broker_setup_state()? != BrokerSetupState::Initialized {
            return Err(Error::Corrupt);
        }
        check_probe_binding(self, target, token)
    }

    /// Validates that the supervisor's private probe inputs belong to this exact
    /// protected identity. Does not contact a Broker or grant enrollment itself.
    pub fn broker_enrollment_candidate(
        &self,
        target: &str,
        token: &str,
    ) -> Result<BrokerEnrollmentCandidate> {
        let record = record(self)?;
        inventory(self)?;
        // Enrollment precedes runtime mutations. It cannot bless an existing
        // service owner, incomplete operation or other native adoption record.
        let snapshot = initial_snapshot(self, &record)?;
        if record.metadata.is_some() {
            return Err(Error::Corrupt);
        }
        let (presence, binding) = inspect_bound(self)?;
        if !presence.credentials_present || !presence.protected_store_present {
            return Err(Error::Corrupt);
        }
        check_probe_binding(self, target, token)?;
        Ok(BrokerEnrollmentCandidate {
            revision: snapshot.generation,
            root: record.root,
            metadata: binding.ok_or(Error::Corrupt)?.enrollment_commitment(),
        })
    }
}

fn check_probe_binding(workspace: &Workspace, target: &str, token: &str) -> Result<()> {
    let service = io::child(&workspace.root, ".service-lasso", false)?;
    let broker = io::child(&service, "secretsbroker", false)?;
    let mut bytes = io::read_private(&broker, "runtime-credentials.json")?.ok_or(Error::Corrupt)?;
    let parsed = json::parse(&bytes, 256 * 1024, 64);
    bytes.fill(0);
    let envelope = parsed?;
    #[cfg(unix)]
    let payload = envelope.get("payload").cloned().ok_or(Error::Corrupt)?;
    #[cfg(windows)]
    let payload = {
        let mut bytes =
            crate::windows::unprotect(envelope["ciphertext"].as_str().ok_or(Error::Corrupt)?)?;
        let parsed = json::parse(&bytes, 256 * 1024, 64);
        bytes.fill(0);
        parsed?
    };
    let credentials: Credentials = serde_json::from_value(payload).map_err(|_| Error::Corrupt)?;
    validate(&credentials, &workspace.path)?;
    #[cfg(unix)]
    let prefix = "unix:";
    #[cfg(windows)]
    let prefix = "pipe:";
    let expected = format!("{prefix}{}", credentials.transport.socket_path);
    let a = Sha256::digest(token.as_bytes());
    let b = Sha256::digest(credentials.api_token.as_bytes());
    let different = a.iter().zip(b.iter()).fold(0u8, |v, (a, b)| v | (a ^ b));
    if target != expected || different != 0 {
        return Err(Error::Corrupt);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn fixture() -> (tempfile::TempDir, Workspace) {
        let root = tempfile::tempdir().unwrap();
        let workspace = create_broker_workspace(root.path().join("workspace")).unwrap();
        (root, workspace)
    }
    // Reference-format metadata fixture only. These tests never claim a genuine
    // Broker probe; the separate wire proof must perform that probe.
    fn install(workspace: &Workspace) -> (String, String) {
        let root = workspace.path.to_str().unwrap();
        let id = format!("slw_{:x}", Sha256::digest(root.to_lowercase().as_bytes()));
        let id = &id[..28];
        #[cfg(unix)]
        let (kind, socket, binding, subject, prefix) = {
            let socket =
                std::env::temp_dir().join(format!("service-lasso-secretsbroker-{id}.sock"));
            let socket = if socket.as_os_str().len() <= 100 {
                socket
            } else {
                format!("/tmp/service-lasso-sb-{id}.sock").into()
            };
            (
                "unix-socket",
                socket.to_str().unwrap().to_owned(),
                "unix-uid",
                unsafe { libc::geteuid() }.to_string(),
                "unix:",
            )
        };
        #[cfg(windows)]
        let (kind, socket, binding, subject, prefix) = (
            "windows-named-pipe",
            format!(r"\\.\pipe\service-lasso-secretsbroker-{id}"),
            "windows-sid",
            crate::windows::current_sid().unwrap(),
            "pipe:",
        );
        let directory = workspace.path.join(".service-lasso/secretsbroker");
        let token = "synthetic-private-api-token-0123456789";
        let master = "synthetic-private-master-key-0123456789";
        let payload = json!({"version":1,"workspaceId":id,"createdAt":"2026-12-23T00:00:00Z",
            "apiToken":token,"launchSigningKey":"synthetic-private-signing-key-0123456789","masterKey":master,
            "transport":{"kind":kind,"socketPath":socket},"transportBinding":{"kind":binding,"subject":subject},
            "storePath":directory.join("store.json"),"auditPath":directory.join("audit.jsonl"),"eventsPath":directory.join("events.jsonl"),"wrapperPath":directory.join("master-key-wrapper.json")});
        let key = super::super::short_id("mk-", master);
        let vault = super::super::short_id(
            "vault-",
            &format!(
                "@secretsbroker:{key}:{}",
                directory.join("store.json").display()
            ),
        );
        let actor =
            super::super::short_id("root-", &format!("@secretsbroker:root-owner:{vault}:{key}"));
        let store = json!({"version":1,"serviceId":"@secretsbroker","secrets":{},"keyId":key,"vaultId":vault,"rootIdentity":{"keyId":key,"vaultId":vault,"rootActorId":actor}});
        let service = io::child(&workspace.root, ".service-lasso", false).unwrap();
        let dir = io::child(&service, "secretsbroker", true).unwrap();
        #[cfg(unix)]
        let envelope = json!({"version":1,"protection":"owner-only-file","payload":payload});
        #[cfg(windows)]
        let envelope = json!({"version":1,"protection":"windows-dpapi-current-user","ciphertext":crate::windows::protect_fixture(&serde_json::to_vec(&payload).unwrap())});
        for (name, value) in [
            ("runtime-credentials.json", envelope),
            ("store.json", store),
        ] {
            io::write_new(&dir, name, &serde_json::to_vec(&value).unwrap()).unwrap();
        }
        (format!("{prefix}{socket}"), token.into())
    }
    #[test]
    fn broker_continuation_rechecks_retained_owner_and_private_inventory() {
        let (root, mut workspace) = fixture();
        let (target, token) = install(&workspace);
        workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap()
            .confirm(&mut workspace)
            .unwrap();
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let key = [1u8; 32];
        let admin = [2u8; 32];
        let workspace_id = workspace.native_workspace_id().unwrap();
        let services_id = crate::native_catalog_id(&services).unwrap();
        let api = "http://127.0.0.1:12345";
        let record = crate::NativeInstance {
            schema_version: 1,
            instance_id: crate::HttpContinuation::owner_id(
                &key,
                &admin,
                &workspace_id,
                &services_id,
                api,
            ),
            workspace_id,
            services_id,
            api: api.into(),
        };
        workspace.publish_native_instance(&record).unwrap();
        workspace.bind_broker_native(&record).unwrap();
        workspace.begin_worker_guards().unwrap();
        let path = workspace.path.clone();
        drop(workspace);
        assert!(crate::HttpContinuation::verify(&path, &services, &[9; 32], &admin).is_err());
        let proof = crate::HttpContinuation::verify(&path, &services, &key, &admin).unwrap();
        let reopened = open_generated_broker_continuation(&path, &services, &proof).unwrap();
        assert_eq!(
            reopened.broker_setup_state().unwrap(),
            BrokerSetupState::Initialized
        );
        assert!(
            reopened
                .verify_broker_runtime_probe(&target, &token)
                .is_ok()
        );
        assert!(
            reopened
                .verify_broker_runtime_probe(&target, "wrong")
                .is_err()
        );
        drop(reopened);
        let locator = path.join(".service-lasso/native-instance.json");
        let mut foreign = record;
        foreign.instance_id = format!("native-owner-{}", "f".repeat(32));
        let bytes = serde_json::to_vec(&foreign).unwrap();
        std::fs::write(&locator, &bytes).unwrap();
        assert!(open_generated_broker_continuation(&path, &services, &proof).is_err());
        assert_eq!(std::fs::read(locator).unwrap(), bytes);
    }
    #[test]
    fn broker_inventory_accepts_only_its_exact_bound_native_locator() {
        let (root, mut workspace) = fixture();
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let record = crate::NativeInstance {
            schema_version: 1,
            workspace_id: workspace.native_workspace_id().unwrap(),
            services_id: crate::native_catalog_id(&services).unwrap(),
            instance_id: format!("native-owner-{}", "a".repeat(32)),
            api: "http://127.0.0.1:12345".into(),
        };
        workspace.publish_native_instance(&record).unwrap();
        assert!(workspace.broker_setup_state().is_err());
        let mut foreign = record.clone();
        foreign.instance_id = format!("native-owner-{}", "b".repeat(32));
        assert!(workspace.bind_broker_native(&foreign).is_err());
        workspace.bind_broker_native(&record).unwrap();
        assert_eq!(
            workspace.broker_setup_state().unwrap(),
            BrokerSetupState::Fresh
        );
        workspace.publish_native_instance(&foreign).unwrap();
        assert!(workspace.broker_setup_state().is_err());
    }
    #[test]
    fn fresh_authority_cannot_be_implicitly_created_or_transplanted() {
        let (root, workspace) = fixture();
        assert_eq!(
            workspace.broker_setup_state().unwrap(),
            BrokerSetupState::Fresh
        );
        assert!(create_broker_workspace(root.path().join("workspace")).is_err());
        let mut foreign = crate::create_private_workspace(root.path().join("foreign")).unwrap();
        assert!(foreign.broker_setup_state().is_err());
        foreign
            .commit(
                0,
                vec![Change::put(KEY, workspace.read(KEY).unwrap().unwrap())],
            )
            .unwrap();
        assert!(foreign.broker_setup_state().is_err());
        let path = foreign.path.clone();
        drop(foreign);
        assert!(open_generated_broker_workspace(path).is_err());
    }
    #[test]
    fn new_only_factories_commit_one_bound_vector_and_preserve_initialized_evolution() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace =
            create_broker_workspace_with(root.path().join("workspace"), |workspace| {
                assert_eq!(workspace.generation()?, 0);
                assert!(workspace.snapshot()?.documents.is_empty());
                Ok(vec![
                    Change::put("operator-inbox-v1", json!({"fixture":"empty-inbox"})),
                    Change::put("service-metrics-v1", json!({"fixture":"pristine-metrics"})),
                ])
            })
            .unwrap();
        assert_eq!(workspace.generation().unwrap(), 1);
        assert_eq!(workspace.snapshot().unwrap().documents.len(), 3);
        assert_eq!(
            workspace.broker_setup_state().unwrap(),
            BrokerSetupState::Fresh
        );
        workspace.broker_initial_snapshot_intact().unwrap();
        let (target, token) = install(&workspace);
        workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap()
            .confirm(&mut workspace)
            .unwrap();
        assert_eq!(workspace.generation().unwrap(), 2);
        workspace.broker_initial_snapshot_intact().unwrap();
        workspace
            .commit(
                2,
                vec![Change::put(
                    "service-metrics-v1",
                    json!({"fixture":"evolved-metrics"}),
                )],
            )
            .unwrap();
        assert!(workspace.broker_initial_snapshot_intact().is_err());
        assert_eq!(
            workspace.broker_setup_state().unwrap(),
            BrokerSetupState::Initialized
        );
    }
    #[test]
    fn failed_or_partial_factory_vectors_never_commit_authority() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("failed");
        assert!(create_broker_workspace_with(&path, |_| Err(Error::Corrupt)).is_err());
        let workspace = Workspace::open(&path).unwrap();
        assert_eq!(workspace.generation().unwrap(), 0);
        assert!(workspace.snapshot().unwrap().documents.is_empty());
        drop(workspace);
        let path = root.path().join("partial");
        assert!(
            create_broker_workspace_with(&path, |_| Ok(vec![Change::put(
                "operator-inbox-v1",
                json!({"fixture":"only-one"})
            )]))
            .is_err()
        );
        let workspace = Workspace::open(path).unwrap();
        assert_eq!(workspace.generation().unwrap(), 0);
        assert!(workspace.snapshot().unwrap().documents.is_empty());
    }
    #[test]
    fn private_probe_binding_and_explicit_confirmation_are_required() {
        let (_root, mut workspace) = fixture();
        let (target, token) = install(&workspace);
        assert!(workspace.broker_setup_state().is_err());
        assert!(
            workspace
                .broker_enrollment_candidate("unix:/foreign", &token)
                .is_err()
        );
        assert!(
            workspace
                .broker_enrollment_candidate(&target, "wrong")
                .is_err()
        );
        let candidate = workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap();
        drop(candidate); // Models a failed probe: no authority was persisted.
        assert!(workspace.broker_setup_state().is_err());
        workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap()
            .confirm(&mut workspace)
            .unwrap();
        assert_eq!(
            workspace.broker_setup_state().unwrap(),
            BrokerSetupState::Initialized
        );
        assert!(
            workspace
                .broker_enrollment_candidate(&target, &token)
                .is_err()
        );
        let path = workspace.path.clone();
        drop(workspace);
        let reopened = open_generated_broker_workspace(path).unwrap();
        assert_eq!(
            reopened.broker_setup_state().unwrap(),
            BrokerSetupState::Initialized
        );
    }
    #[test]
    fn runtime_probe_requires_prior_confirmation_and_never_changes_authority() {
        let (_root, mut workspace) = fixture();
        assert!(
            workspace
                .verify_broker_runtime_probe("unix:/foreign", "wrong")
                .is_err()
        );
        let (target, token) = install(&workspace);
        assert!(
            workspace
                .verify_broker_runtime_probe(&target, &token)
                .is_err()
        );
        // Unit-only confirmation models the probe. The wire fixture must use
        // the genuine Broker before exercising the runtime consumer.
        workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap()
            .confirm(&mut workspace)
            .unwrap();
        let state = workspace
            .path
            .join(".service-lasso/native-state/state.json");
        let before = std::fs::read(&state).unwrap();
        assert!(
            workspace
                .verify_broker_runtime_probe(&target, &token)
                .is_ok()
        );
        assert!(
            workspace
                .verify_broker_runtime_probe("unix:/foreign", &token)
                .is_err()
        );
        assert!(
            workspace
                .verify_broker_runtime_probe(&target, "wrong")
                .is_err()
        );
        assert_eq!(std::fs::read(&state).unwrap(), before);
        let path = workspace.path.clone();
        drop(workspace);
        let reopened = open_generated_broker_workspace(path).unwrap();
        assert!(
            reopened
                .verify_broker_runtime_probe(&target, &token)
                .is_ok()
        );
        assert_eq!(std::fs::read(&state).unwrap(), before);
        std::fs::remove_file(
            reopened
                .path
                .join(".service-lasso/secretsbroker/store.json"),
        )
        .unwrap();
        assert!(
            reopened
                .verify_broker_runtime_probe(&target, &token)
                .is_err()
        );
        assert_eq!(std::fs::read(&state).unwrap(), before);
    }

    #[test]
    fn changed_metadata_or_generation_fences_pending_confirmation() {
        let (_root, mut workspace) = fixture();
        let (target, token) = install(&workspace);
        let candidate = workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap();
        workspace
            .commit(
                workspace.generation().unwrap(),
                vec![Change::put("other", json!({}))],
            )
            .unwrap();
        assert!(candidate.confirm(&mut workspace).is_err());
        assert!(workspace.broker_setup_state().is_err());
        let (_root, mut workspace) = fixture();
        let (target, token) = install(&workspace);
        let candidate = workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap();
        let path = workspace
            .path
            .join(".service-lasso/secretsbroker/store.json");
        let mut value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        value["keyId"] = json!("foreign");
        std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(candidate.confirm(&mut workspace).is_err());
        assert!(workspace.broker_setup_state().is_err());
    }
    #[test]
    fn initialized_store_disappearance_and_extra_state_never_become_fresh() {
        let (_root, mut workspace) = fixture();
        let (target, token) = install(&workspace);
        workspace
            .broker_enrollment_candidate(&target, &token)
            .unwrap()
            .confirm(&mut workspace)
            .unwrap();
        let service = io::child(&workspace.root, ".service-lasso", false).unwrap();
        io::write_new(&service, "foreign.json", b"{}").unwrap();
        assert!(workspace.broker_setup_state().is_err());
        io::remove(&service, "foreign.json").unwrap();
        std::fs::remove_file(
            workspace
                .path
                .join(".service-lasso/secretsbroker/store.json"),
        )
        .unwrap();
        assert!(workspace.broker_setup_state().is_err());
    }
    #[test]
    fn unadmitted_origin_refusal_never_recovers_a_foreign_journal() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("foreign");
        let mut workspace = crate::create_private_workspace(&path).unwrap();
        workspace
            .commit(0, vec![Change::put("foreign", json!({"accepted":true}))])
            .unwrap();
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = workspace.commit_observed(
                1,
                vec![Change::put("foreign", json!({"accepted":false}))],
                |phase| {
                    if matches!(phase, crate::CommitPhase::JournalSynced) {
                        panic!("controlled interruption");
                    }
                },
            );
        }));
        assert!(interrupted.is_err());
        drop(workspace);
        let journal = path.join(".service-lasso/native-state/journal.json");
        let before = std::fs::read(&journal).unwrap();
        assert!(open_generated_broker_workspace(&path).is_err());
        assert_eq!(std::fs::read(journal).unwrap(), before);
        let recovered = Workspace::open(&path).unwrap();
        assert_eq!(
            recovered.read("foreign").unwrap(),
            Some(json!({"accepted":true}))
        );
    }
}
