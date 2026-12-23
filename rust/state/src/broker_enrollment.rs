//! Explicit generated-root authority; metadata is never adoption authority.
//! This is a child of `broker`, keeping protected fields inside the state crate.
use super::{Credentials, inspect_bound, root_enrollment_commitment, validate};
use crate::{Change, Error, Result, Workspace, io, json};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

const KEY: &str = "broker-enrollment";
const SCHEMA: &str = "service-lasso.generated-broker-workspace.v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    schema: String,
    root: String,
    metadata: Option<String>,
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
    let mut workspace = crate::create_private_workspace(path)?;
    let root = root_enrollment_commitment(&workspace)?;
    let record = Enrollment {
        schema: SCHEMA.into(),
        root,
        metadata: None,
    };
    workspace.commit(
        0,
        vec![Change::put(
            KEY,
            serde_json::to_value(record).map_err(|_| Error::Corrupt)?,
        )],
    )?;
    Ok(workspace)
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

fn record(workspace: &Workspace) -> Result<Enrollment> {
    let value = workspace.read(KEY)?.ok_or(Error::Unsupported)?;
    let record: Enrollment = serde_json::from_value(value).map_err(|_| Error::Corrupt)?;
    if record.schema != SCHEMA || record.root != root_enrollment_commitment(workspace)? {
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
        if name != "native-state" && name != "secretsbroker" {
            return Err(Error::UnsafePath);
        }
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
        let snapshot = self.snapshot()?;
        if record.metadata.is_some()
            || snapshot.documents.len() != 1
            || !snapshot.documents.contains_key(KEY)
        {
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
