//! Redacted reference Broker runtime identity presence. No public secret accessor.
use crate::{Error, Result, Workspace, io, json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[path = "broker_enrollment.rs"]
pub(crate) mod enrollment;
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrokerRuntimePresence {
    pub credentials_present: bool,
    pub protected_store_present: bool,
    pub version: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Credentials {
    version: u32,
    workspace_id: String,
    created_at: String,
    api_token: String,
    launch_signing_key: String,
    master_key: String,
    transport: Transport,
    transport_binding: Binding,
    store_path: String,
    audit_path: String,
    events_path: String,
    wrapper_path: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transport {
    kind: String,
    socket_path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    kind: String,
    subject: String,
}

#[derive(PartialEq, Eq)]
pub(crate) struct BrokerRuntimeMetadataBinding([u8; 32]);
impl BrokerRuntimeMetadataBinding {
    // Consumed by the separately owned enrollment module (#2300).
    // Safe metadata commitment only; never a bearer credential or adoption authority.
    #[allow(dead_code)]
    pub(crate) fn enrollment_commitment(&self) -> String {
        let mut value = String::from("broker-runtime-metadata-v1:");
        for byte in self.0 {
            use std::fmt::Write;
            write!(&mut value, "{byte:02x}").unwrap();
        }
        value
    }
}

// Nonsecret root/owner equality only; enrollment authority is recorded separately.
pub(crate) fn root_enrollment_commitment(workspace: &Workspace) -> Result<String> {
    workspace.verify()?;
    let mut identity = Sha256::new();
    identity.update(b"service-lasso.broker-enrollment-root.v1");
    identity.update(workspace.path.as_os_str().as_encoded_bytes());
    io::hash_identity(&mut identity, &workspace.root.dir_metadata()?);
    #[cfg(unix)]
    identity.update(unsafe { libc::geteuid() }.to_le_bytes());
    #[cfg(windows)]
    identity.update(crate::windows::current_sid()?.as_bytes());
    Ok(format!(
        "broker-enrollment-root-v1:{:x}",
        identity.finalize()
    ))
}

pub(crate) fn inspect(workspace: &Workspace) -> Result<BrokerRuntimePresence> {
    Ok(inspect_bound(workspace)?.0)
}
// Metadata equality only: this witness never authorizes replacement-store adoption.
// Enrollment must independently probe the private Broker and record explicit authority.
pub(crate) fn inspect_bound(
    workspace: &Workspace,
) -> Result<(BrokerRuntimePresence, Option<BrokerRuntimeMetadataBinding>)> {
    workspace.verify()?;
    let service = io::child(&workspace.root, ".service-lasso", false)?;
    let broker = match io::child(&service, "secretsbroker", false) {
        Ok(dir) => dir,
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                BrokerRuntimePresence {
                    credentials_present: false,
                    protected_store_present: false,
                    version: None,
                },
                None,
            ));
        }
        Err(e) => return Err(e),
    };
    let store = read_store(&broker)?;
    let protected_store_present = store.is_some();
    let Some(mut bytes) = io::read_private(&broker, "runtime-credentials.json")? else {
        return Ok((
            BrokerRuntimePresence {
                credentials_present: false,
                protected_store_present,
                version: None,
            },
            None,
        ));
    };
    let mut identity = Sha256::new();
    identity.update(b"service-lasso.broker-runtime-binding.v1");
    identity.update(root_enrollment_commitment(workspace)?.as_bytes());
    io::hash_identity(&mut identity, &broker.dir_metadata()?);
    identity.update(&bytes);
    let parsed = json::parse(&bytes, 256 * 1024, 64);
    bytes.fill(0);
    let envelope = parsed?;
    if envelope.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(Error::Unsupported);
    }
    #[cfg(unix)]
    let payload = {
        if envelope.get("protection").and_then(Value::as_str) != Some("owner-only-file") {
            return Err(Error::Corrupt);
        }
        envelope.get("payload").cloned().ok_or(Error::Corrupt)?
    };
    #[cfg(windows)]
    let payload = {
        if envelope.get("protection").and_then(Value::as_str) != Some("windows-dpapi-current-user")
        {
            return Err(Error::Corrupt);
        }
        let mut plaintext = crate::windows::unprotect(
            envelope
                .get("ciphertext")
                .and_then(Value::as_str)
                .ok_or(Error::Corrupt)?,
        )?;
        let result = json::parse(&plaintext, 256 * 1024, 64);
        plaintext.fill(0);
        result?
    };
    let credentials: Credentials = serde_json::from_value(payload).map_err(|_| Error::Corrupt)?;
    validate(&credentials, &workspace.path)?;
    if let Some(store) = &store {
        identity.update(validate_store_identity(store, &credentials)?.as_bytes());
    }
    let binding = BrokerRuntimeMetadataBinding(identity.finalize().into());
    // Bind the held Broker directory to the current workspace name after reads.
    workspace.verify()?;
    let named_service = io::child(&workspace.root, ".service-lasso", false)?;
    let named_broker = io::child(&named_service, "secretsbroker", false)?;
    if !io::same(&service.dir_metadata()?, &named_service.dir_metadata()?)
        || !io::same(&broker.dir_metadata()?, &named_broker.dir_metadata()?)
    {
        return Err(Error::UnsafePath);
    }
    if read_store(&broker)? != store {
        return Err(Error::UnsafePath);
    }
    Ok((
        BrokerRuntimePresence {
            credentials_present: true,
            protected_store_present,
            version: Some(1),
        },
        Some(binding),
    ))
}
fn read_store(dir: &cap_std::fs::Dir) -> Result<Option<Value>> {
    let Some(bytes) = io::read_private(dir, "store.json")? else {
        return Ok(None);
    };
    let value = json::parse(&bytes, crate::MAX_BYTES, 4096)?;
    if value.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(Error::Unsupported);
    }
    if value.get("serviceId").and_then(Value::as_str) != Some("@secretsbroker")
        || !value.get("secrets").is_some_and(Value::is_object)
    {
        return Err(Error::Corrupt);
    }
    Ok(Some(value))
}
fn short_id(prefix: &str, value: &str) -> String {
    format!(
        "{prefix}{}",
        &format!("{:x}", Sha256::digest(value.as_bytes()))[..16]
    )
}
// These are the pinned Broker's published logical identifiers, not decryption proof.
// Enrollment must independently establish availability through the private Broker.
fn validate_store_identity(store: &Value, credentials: &Credentials) -> Result<String> {
    let key = short_id("mk-", credentials.master_key.trim());
    let vault = short_id(
        "vault-",
        &format!("@secretsbroker:{key}:{}", credentials.store_path),
    );
    let actor = short_id("root-", &format!("@secretsbroker:root-owner:{vault}:{key}"));
    let root = store.get("rootIdentity").ok_or(Error::Corrupt)?;
    if store.get("keyId").and_then(Value::as_str) != Some(key.as_str())
        || store.get("vaultId").and_then(Value::as_str) != Some(vault.as_str())
        || root.get("keyId").and_then(Value::as_str) != Some(key.as_str())
        || root.get("vaultId").and_then(Value::as_str) != Some(vault.as_str())
        || root.get("rootActorId").and_then(Value::as_str) != Some(actor.as_str())
    {
        return Err(Error::Corrupt);
    }
    Ok(format!("{key}:{vault}:{actor}"))
}
fn validate(c: &Credentials, root: &Path) -> Result<()> {
    if c.version != 1 {
        return Err(Error::Unsupported);
    }
    let root_text = root.to_str().ok_or(Error::UnsafePath)?;
    let workspace_id = format!(
        "slw_{:x}",
        Sha256::digest(root_text.to_lowercase().as_bytes())
    );
    let workspace_id = &workspace_id[..28];
    let directory = root.join(".service-lasso/secretsbroker");
    let paths = [
        (&c.store_path, "store.json"),
        (&c.audit_path, "audit.jsonl"),
        (&c.events_path, "events.jsonl"),
        (&c.wrapper_path, "master-key-wrapper.json"),
    ];
    if c.workspace_id != workspace_id
        || c.created_at.is_empty()
        || c.created_at.len() > 64
        || [&c.api_token, &c.launch_signing_key, &c.master_key]
            .iter()
            .any(|v| !(32..=4096).contains(&v.len()) || !v.bytes().all(|b| b.is_ascii_graphic()))
        || paths
            .iter()
            .any(|(actual, name)| Path::new(actual) != directory.join(name))
    {
        return Err(Error::Corrupt);
    }
    #[cfg(unix)]
    {
        let candidate =
            std::env::temp_dir().join(format!("service-lasso-secretsbroker-{workspace_id}.sock"));
        let expected = if candidate.as_os_str().as_encoded_bytes().len() <= 100 {
            candidate
        } else {
            format!("/tmp/service-lasso-sb-{workspace_id}.sock").into()
        };
        if c.transport.kind != "unix-socket"
            || Path::new(&c.transport.socket_path) != expected
            || c.transport_binding.kind != "unix-uid"
            || c.transport_binding.subject != unsafe { libc::geteuid() }.to_string()
        {
            return Err(Error::Corrupt);
        }
    }
    #[cfg(windows)]
    if c.transport.kind != "windows-named-pipe"
        || c.transport.socket_path
            != format!(r"\\.\pipe\service-lasso-secretsbroker-{workspace_id}")
        || c.transport_binding.kind != "windows-sid"
        || c.transport_binding.subject != crate::windows::current_sid()?
    {
        return Err(Error::Corrupt);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (tempfile::TempDir, Workspace) {
        let tmp = tempfile::tempdir().unwrap();
        let workspace = crate::create_private_workspace(tmp.path().join("workspace")).unwrap();
        (tmp, workspace)
    }
    fn payload(w: &Workspace) -> Value {
        let workspace_id = format!(
            "slw_{:x}",
            Sha256::digest(w.path.to_str().unwrap().to_lowercase().as_bytes())
        );
        let workspace_id = &workspace_id[..28];
        let directory = w.path.join(".service-lasso/secretsbroker");
        #[cfg(unix)]
        let (kind, socket, binding, subject) = {
            let candidate = std::env::temp_dir()
                .join(format!("service-lasso-secretsbroker-{workspace_id}.sock"));
            let socket = if candidate.as_os_str().as_encoded_bytes().len() <= 100 {
                candidate
            } else {
                format!("/tmp/service-lasso-sb-{workspace_id}.sock").into()
            };
            (
                "unix-socket",
                socket.to_str().unwrap().to_owned(),
                "unix-uid",
                unsafe { libc::geteuid() }.to_string(),
            )
        };
        #[cfg(windows)]
        let (kind, socket, binding, subject) = (
            "windows-named-pipe",
            format!(r"\\.\pipe\service-lasso-secretsbroker-{workspace_id}"),
            "windows-sid",
            crate::windows::current_sid().unwrap(),
        );
        json!({"version":1,"workspaceId":workspace_id,"createdAt":"2026-12-23T00:00:00Z",
            "apiToken":"synthetic-private-api-token-0123456789","launchSigningKey":"synthetic-private-signing-key-0123456789","masterKey":"synthetic-private-master-key-0123456789",
            "transport":{"kind":kind,"socketPath":socket},"transportBinding":{"kind":binding,"subject":subject},
            "storePath":directory.join("store.json"),"auditPath":directory.join("audit.jsonl"),"eventsPath":directory.join("events.jsonl"),"wrapperPath":directory.join("master-key-wrapper.json")})
    }
    fn store_payload(w: &Workspace) -> Value {
        let p = payload(w);
        let key = short_id("mk-", p["masterKey"].as_str().unwrap());
        let vault = short_id(
            "vault-",
            &format!("@secretsbroker:{key}:{}", p["storePath"].as_str().unwrap()),
        );
        let actor = short_id("root-", &format!("@secretsbroker:root-owner:{vault}:{key}"));
        json!({"version":1,"serviceId":"@secretsbroker","secrets":{},"keyId":key,"vaultId":vault,"rootIdentity":{"keyId":key,"vaultId":vault,"rootActorId":actor}})
    }
    fn directory(w: &Workspace) -> cap_std::fs::Dir {
        let service = io::child(&w.root, ".service-lasso", false).unwrap();
        io::child(&service, "secretsbroker", true).unwrap()
    }
    fn write_credentials(w: &Workspace, value: Value) {
        let dir = directory(w);
        #[cfg(unix)]
        let envelope = json!({"version":1,"protection":"owner-only-file","payload":value});
        #[cfg(windows)]
        let envelope = json!({"version":1,"protection":"windows-dpapi-current-user","ciphertext":crate::windows::protect_fixture(&serde_json::to_vec(&value).unwrap())});
        io::write_new(
            &dir,
            "runtime-credentials.json",
            &serde_json::to_vec(&envelope).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn fresh_root_commitment_is_stable_and_bound_to_root_owner() {
        let (_tmp, w) = fixture();
        let (_other, other) = fixture();
        let commitment = root_enrollment_commitment(&w).unwrap();
        assert_eq!(commitment, root_enrollment_commitment(&w).unwrap());
        assert_ne!(commitment, root_enrollment_commitment(&other).unwrap());
        assert!(commitment.starts_with("broker-enrollment-root-v1:"));
        assert!(!commitment.contains(w.path.to_str().unwrap()));
    }
    #[test]
    fn fresh_and_existing_store_are_distinct_without_credentials() {
        let (_tmp, w) = fixture();
        let empty = w.broker_runtime_presence().unwrap();
        assert!(
            !empty.credentials_present && !empty.protected_store_present && empty.version.is_none()
        );
        let dir = directory(&w);
        io::write_new(
            &dir,
            "store.json",
            &serde_json::to_vec(&store_payload(&w)).unwrap(),
        )
        .unwrap();
        let existing = w.broker_runtime_presence().unwrap();
        assert!(!existing.credentials_present && existing.protected_store_present);
    }
    #[test]
    fn identity_and_store_presence_do_not_require_wrapper_or_live_broker() {
        let (_tmp, w) = fixture();
        write_credentials(&w, payload(&w));
        let identity = w.broker_runtime_presence().unwrap();
        assert!(identity.credentials_present && !identity.protected_store_present);
        let service = io::child(&w.root, ".service-lasso", false).unwrap();
        let dir = io::child(&service, "secretsbroker", false).unwrap();
        io::write_new(
            &dir,
            "store.json",
            &serde_json::to_vec(&store_payload(&w)).unwrap(),
        )
        .unwrap();
        let ready = w.broker_runtime_presence().unwrap();
        assert!(ready.credentials_present && ready.protected_store_present);
        assert_eq!(ready.version, Some(1));
        let output = serde_json::to_string(&ready).unwrap();
        assert_eq!(
            output,
            "{\"credentialsPresent\":true,\"protectedStorePresent\":true,\"version\":1}"
        );
    }
    #[test]
    fn invalid_identity_fields_never_become_fresh() {
        for field in [
            "workspaceId",
            "apiToken",
            "launchSigningKey",
            "masterKey",
            "storePath",
            "auditPath",
            "eventsPath",
            "wrapperPath",
            "createdAt",
        ] {
            let (_tmp, w) = fixture();
            let mut value = payload(&w);
            value[field] = json!("");
            write_credentials(&w, value);
            assert!(w.broker_runtime_presence().is_err(), "{field}");
        }
        for value in [
            json!({"kind":"loopback-http","socketPath":"http://127.0.0.1:1"}),
            json!({"kind":"unix-socket","socketPath":"/foreign.sock"}),
        ] {
            let (_tmp, w) = fixture();
            let mut p = payload(&w);
            p["transport"] = value;
            write_credentials(&w, p);
            assert!(w.broker_runtime_presence().is_err());
        }
        let (_tmp, w) = fixture();
        let mut p = payload(&w);
        p["transportBinding"]["subject"] = json!("foreign");
        write_credentials(&w, p);
        assert!(w.broker_runtime_presence().is_err());
    }
    #[test]
    fn duplicate_malformed_and_new_envelopes_are_refused() {
        for bytes in [
            b"{\"version\":1,\"version\":1}".as_slice(),
            b"not-json",
            b"{\"version\":2}",
        ] {
            let (_tmp, w) = fixture();
            let dir = directory(&w);
            io::write_new(&dir, "runtime-credentials.json", bytes).unwrap();
            assert!(w.broker_runtime_presence().is_err());
        }
    }
    #[test]
    fn normal_atomic_store_replacement_keeps_stable_binding() {
        let (_tmp, w) = fixture();
        write_credentials(&w, payload(&w));
        let service = io::child(&w.root, ".service-lasso", false).unwrap();
        let dir = io::child(&service, "secretsbroker", false).unwrap();
        io::write_new(
            &dir,
            "store.json",
            &serde_json::to_vec(&store_payload(&w)).unwrap(),
        )
        .unwrap();
        let (_, before) = inspect_bound(&w).unwrap();
        io::write_new(
            &dir,
            "replacement.json",
            &serde_json::to_vec(&{
                let mut value = store_payload(&w);
                value["updatedAt"] = json!("2026-12-24T00:00:00Z");
                value
            })
            .unwrap(),
        )
        .unwrap();
        dir.rename("replacement.json", &dir, "store.json").unwrap();
        let (presence, after) = inspect_bound(&w).unwrap();
        assert!(presence.protected_store_present && before == after);
        let commitment = before.as_ref().unwrap().enrollment_commitment();
        assert_eq!(commitment, after.as_ref().unwrap().enrollment_commitment());
        assert_eq!(commitment.len(), 91);
        let (_foreign, foreign_workspace) = fixture();
        let unrelated = store_payload(&foreign_workspace);
        io::write_new(
            &dir,
            "foreign.json",
            &serde_json::to_vec(&unrelated).unwrap(),
        )
        .unwrap();
        dir.rename("foreign.json", &dir, "store.json").unwrap();
        assert!(matches!(inspect_bound(&w), Err(Error::Corrupt)));
        io::remove(&dir, "store.json").unwrap();
        io::write_new(
            &dir,
            "store.json",
            br#"{"version":2,"serviceId":"@secretsbroker","secrets":{}}"#,
        )
        .unwrap();
        assert!(matches!(inspect_bound(&w), Err(Error::Unsupported)));
    }
    #[cfg(unix)]
    #[test]
    fn redirected_or_untrusted_store_replacement_is_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let (_tmp, w) = fixture();
        write_credentials(&w, payload(&w));
        let file = w.path.join(".service-lasso/secretsbroker/store.json");
        std::fs::write(&file, serde_json::to_vec(&store_payload(&w)).unwrap()).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(inspect_bound(&w), Err(Error::Owner)));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::rename(&file, file.with_extension("original")).unwrap();
        symlink(file.with_extension("original"), &file).unwrap();
        assert!(matches!(inspect_bound(&w), Err(Error::UnsafePath)));
    }
    #[cfg(unix)]
    #[test]
    fn untrusted_read_permissions_symlinks_and_hardlinks_are_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let (_tmp, w) = fixture();
        write_credentials(&w, payload(&w));
        let file = w
            .path
            .join(".service-lasso/secretsbroker/runtime-credentials.json");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(w.broker_runtime_presence(), Err(Error::Owner)));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::hard_link(&file, file.with_extension("linked")).unwrap();
        assert!(matches!(
            w.broker_runtime_presence(),
            Err(Error::UnsafePath)
        ));
        std::fs::remove_file(file.with_extension("linked")).unwrap();
        std::fs::rename(&file, file.with_extension("real")).unwrap();
        symlink(file.with_extension("real"), &file).unwrap();
        assert!(matches!(
            w.broker_runtime_presence(),
            Err(Error::UnsafePath)
        ));
    }
}
