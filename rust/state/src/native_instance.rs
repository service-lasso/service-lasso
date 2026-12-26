//! Fixed-path native discovery. A record is a locator, never owner authority.
use crate::{Error, Result, Workspace, io};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
const NAME: &str = "native-instance.json";
const PENDING: &str = "native-instance.pending.json";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeInstance {
    pub schema_version: u8,
    pub workspace_id: String,
    pub services_id: String,
    pub instance_id: String,
    pub api: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_tag: Option<String>,
}
fn hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl NativeInstance {
    pub fn validate(&self) -> Result<()> {
        let port = self
            .api
            .strip_prefix("http://127.0.0.1:")
            .ok_or(Error::Corrupt)?;
        if self.artifact_tag.as_deref().is_some_and(|tag| !hex(tag))
            || self.schema_version != 1
            || !hex(&self.workspace_id)
            || !hex(&self.services_id)
            || !self
                .instance_id
                .strip_prefix("native-owner-")
                .is_some_and(|s| {
                    s.len() == 32
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
            || port.is_empty()
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().ok().is_none_or(|p| p == 0)
            || port.parse::<u16>().unwrap().to_string() != port
        {
            return Err(Error::Corrupt);
        }
        Ok(())
    }
}
/// Fixed-domain bytes for possession of an existing API credential hash.
/// All fields are closed ASCII identities; no separate key is introduced.
pub fn native_possession_message(
    record: &NativeInstance,
    role: &str,
    nonce: &str,
) -> Result<Vec<u8>> {
    record.validate()?;
    if !matches!(role, "admin" | "observer") || !hex(nonce) {
        return Err(Error::Corrupt);
    }
    let mut message = if record.artifact_tag.is_some() {
        b"service-lasso.native-possession.artifact.v1\0".to_vec()
    } else {
        b"service-lasso.native-possession.v1\0".to_vec()
    };
    for value in [
        role,
        &record.instance_id,
        &record.workspace_id,
        &record.services_id,
        &record.api,
        nonce,
    ] {
        message.extend_from_slice(value.as_bytes());
        message.push(0);
    }
    if let Some(tag) = &record.artifact_tag {
        message.extend_from_slice(tag.as_bytes());
        message.push(0);
    }
    Ok(message)
}
pub(crate) fn root_identity(root: &cap_std::fs::Dir) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.native-workspace.v1\0");
    io::hash_identity(&mut hash, &root.dir_metadata()?);
    Ok(format!("{:x}", hash.finalize()))
}
fn verify_directories(
    path: &Path,
    root: &cap_std::fs::Dir,
    sl: &cap_std::fs::Dir,
    state: &cap_std::fs::Dir,
) -> Result<()> {
    let named_root = io::root(path)?;
    let named_sl = io::child(&named_root, ".service-lasso", false)?;
    let named_state = io::child(&named_sl, "native-state", false)?;
    if !io::same(&root.dir_metadata()?, &named_root.dir_metadata()?)
        || !io::same(&sl.dir_metadata()?, &named_sl.dir_metadata()?)
        || !io::same(&state.dir_metadata()?, &named_state.dir_metadata()?)
    {
        return Err(Error::UnsafePath);
    }
    Ok(())
}
/// Physical catalog namespace binding; changing ordinary catalog members does
/// not change the identity of the selected lane. This grants no execution.
pub fn native_catalog_id(path: &Path) -> Result<String> {
    let root = io::catalog_root(path)?;
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.native-catalog.v1\0");
    io::hash_identity(&mut hash, &root.dir_metadata()?);
    if !io::same(
        &root.dir_metadata()?,
        &io::catalog_root(path)?.dir_metadata()?,
    ) {
        return Err(Error::UnsafePath);
    }
    Ok(format!("{:x}", hash.finalize()))
}
/// Read only the fixed discovery record; never opens or recovers a journal.
pub fn read_native_instance(path: &Path) -> Result<Option<NativeInstance>> {
    let root = io::root(path)?;
    let sl = io::child(&root, ".service-lasso", false)?;
    let state = io::child(&sl, "native-state", false)?;
    // A bare/legacy workspace is not a native lane, even if it has a planted record.
    io::open(&state, "lease", false)?;
    let value = io::read_private(&sl, NAME)?
        .map(|raw| {
            crate::decode_bounded_json(&raw).and_then(|value| {
                serde_json::from_value::<NativeInstance>(value).map_err(|_| Error::Corrupt)
            })
        })
        .transpose()?;
    if let Some(raw) = io::read_private(&sl, PENDING)? {
        let pending: NativeInstance = serde_json::from_value(crate::decode_bounded_json(&raw)?)
            .map_err(|_| Error::Corrupt)?;
        pending.validate()?;
        if pending.workspace_id != root_identity(&root)? {
            return Err(Error::UnsafePath);
        }
    }
    if let Some(value) = &value {
        value.validate()?;
        if value.workspace_id != root_identity(&root)? {
            return Err(Error::UnsafePath);
        }
    }
    verify_directories(path, &root, &sl, &state)?;
    Ok(value)
}
/// Availability observation only. A free lease does not grant adoption authority.
pub fn native_lease_available(path: &Path) -> Result<bool> {
    let root = io::root(path)?;
    let sl = io::child(&root, ".service-lasso", false)?;
    let state = io::child(&sl, "native-state", false)?;
    let lease = io::open(&state, "lease", false)?.into_std();
    let available = match lease.try_lock_exclusive() {
        Ok(()) => {
            FileExt::unlock(&lease)?;
            true
        }
        Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => false,
        Err(error) => return Err(error.into()),
    };
    verify_directories(path, &root, &sl, &state)?;
    Ok(available)
}
/// One supervised HTTP incarnation. Never persisted or printed.
pub struct HttpContinuation {
    previous: NativeInstance,
}

impl HttpContinuation {
    /// The existing random owner identifier doubles as a commitment to
    /// a fresh, high-entropy parent-held value and the exact physical lane.
    pub fn owner_id(
        key: &[u8; 32],
        admin: &[u8; 32],
        workspace: &str,
        services: &str,
        api: &str,
    ) -> String {
        let mut hash = Sha256::new();
        hash.update(b"service-lasso.supervised-http.v1\0");
        hash.update(key);
        hash.update(admin);
        for field in [workspace, services, api] {
            hash.update(field.as_bytes());
            hash.update([0]);
        }
        format!("native-owner-{}", &format!("{:x}", hash.finalize())[..32])
    }
    pub fn verify(path: &Path, services: &Path, key: &[u8; 32], admin: &[u8; 32]) -> Result<Self> {
        let previous = read_native_instance(path)?.ok_or(Error::UnsafePath)?;
        if previous.services_id != native_catalog_id(services)?
            || previous.instance_id
                != Self::owner_id(
                    key,
                    admin,
                    &previous.workspace_id,
                    &previous.services_id,
                    &previous.api,
                )
        {
            return Err(Error::UnsafePath);
        }
        Ok(Self { previous })
    }
    pub fn recheck(&self, ws: &Workspace, services: &Path) -> Result<()> {
        ws.verify()?;
        let sl = io::child(&ws.root, ".service-lasso", false)?;
        if io::read_private(&sl, PENDING)?.is_some()
            || ws.native_workspace_id()? != self.previous.workspace_id
            || native_catalog_id(services)? != self.previous.services_id
            || read_native_instance(&ws.path)?.as_ref() != Some(&self.previous)
            || io::read_private(&sl, NAME)?.as_deref()
                != Some(
                    serde_json::to_vec(&self.previous)
                        .map_err(|_| Error::Corrupt)?
                        .as_slice(),
                )
        {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
    pub fn acquire(&self, path: &Path, services: &Path) -> Result<Workspace> {
        let ws = Workspace::acquire(path, false, Some(&self.previous.workspace_id))?;
        self.recheck(&ws, services)?;
        ws.recover()?;
        self.recheck(&ws, services)?;
        Ok(ws)
    }
}
impl Workspace {
    /// Read-only retirement fact under this lease; never selection authority alone.
    pub fn native_instance_retired(&self) -> Result<bool> {
        self.verify()?;
        let sl = io::child(&self.root, ".service-lasso", false)?;
        let retired =
            io::read_private(&sl, NAME)?.is_none() && io::read_private(&sl, PENDING)?.is_none();
        self.verify()?;
        Ok(retired)
    }
    pub fn native_workspace_id(&self) -> Result<String> {
        self.verify()?;
        root_identity(&self.root)
    }
    /// Retire only this exact transient locator while the caller holds the
    /// native lease. Lifecycle admission is separately checked by the owner.
    pub fn retire_native_instance(&self, expected: &NativeInstance) -> Result<()> {
        self.verify()?;
        expected.validate()?;
        if expected.workspace_id != root_identity(&self.root)? {
            return Err(Error::UnsafePath);
        }
        let sl = io::child(&self.root, ".service-lasso", false)?;
        for name in [NAME, PENDING] {
            if let Some(raw) = io::read_private(&sl, name)? {
                let value: NativeInstance =
                    serde_json::from_value(crate::decode_bounded_json(&raw)?)
                        .map_err(|_| Error::Corrupt)?;
                value.validate()?;
                if &value != expected {
                    return Err(Error::UnsafePath);
                }
            }
        }
        self.verify()?;
        io::remove(&sl, NAME)?;
        io::remove(&sl, PENDING)?;
        self.verify()
    }
    pub fn publish_native_instance(&self, value: &NativeInstance) -> Result<()> {
        self.verify()?;
        value.validate()?;
        if value.workspace_id != root_identity(&self.root)? {
            return Err(Error::UnsafePath);
        }
        let sl = io::child(&self.root, ".service-lasso", false)?;
        // Preserve malformed/foreign records as blockers rather than overwriting them.
        if let Some(raw) = io::read_private(&sl, NAME)? {
            let old: NativeInstance = serde_json::from_value(crate::decode_bounded_json(&raw)?)
                .map_err(|_| Error::Corrupt)?;
            old.validate()?;
            if old.workspace_id != value.workspace_id {
                return Err(Error::UnsafePath);
            }
        }
        if let Some(raw) = io::read_private(&sl, PENDING)? {
            let old: NativeInstance = serde_json::from_value(crate::decode_bounded_json(&raw)?)
                .map_err(|_| Error::Corrupt)?;
            old.validate()?;
            if old.workspace_id != value.workspace_id {
                return Err(Error::UnsafePath);
            }
            io::remove(&sl, PENDING)?;
        }
        io::write_new(
            &sl,
            PENDING,
            &serde_json::to_vec(value).map_err(|_| Error::Corrupt)?,
        )?;
        self.verify()?;
        sl.rename(PENDING, &sl, NAME)?;
        io::sync_dir(&sl)?;
        self.verify()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_locator_fact_requires_both_fixed_names_absent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace");
        let workspace = crate::create_private_workspace(&path).unwrap();
        let sl = io::child(&workspace.root, ".service-lasso", false).unwrap();
        assert!(workspace.native_instance_retired().unwrap());
        for name in [NAME, PENDING] {
            io::write_new(&sl, name, b"retained evidence").unwrap();
            assert!(!workspace.native_instance_retired().unwrap());
            assert_eq!(
                io::read_private(&sl, name).unwrap().unwrap(),
                b"retained evidence"
            );
            io::remove(&sl, name).unwrap();
            assert!(workspace.native_instance_retired().unwrap());
        }
    }
    #[test]
    fn catalog_identity_is_physical_and_does_not_open_workspace() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let id = native_catalog_id(&first).unwrap();
        assert_ne!(id, native_catalog_id(&second).unwrap());
        assert_eq!(id, native_catalog_id(&first).unwrap());
        assert!(!first.join(".service-lasso").exists());
        #[cfg(unix)]
        {
            let alias = root.path().join("alias");
            std::os::unix::fs::symlink(&first, &alias).unwrap();
            assert!(native_catalog_id(&alias).is_err());
            assert_eq!(id, native_catalog_id(&first).unwrap());
        }
    }
    #[cfg(windows)]
    #[test]
    fn canonical_disk_catalog_is_equivalent_without_widening_workspace_namespaces() {
        use std::path::{Component, PathBuf, Prefix};
        let root = tempfile::tempdir().unwrap();
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let canonical = services.canonicalize().unwrap();
        assert!(
            matches!(canonical.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)))
        );
        let id = native_catalog_id(&services).unwrap();
        assert_eq!(id, native_catalog_id(&canonical).unwrap());
        let work = root.path().join("workspace");
        let workspace = crate::create_private_workspace(&work).unwrap();
        let before = workspace.snapshot().unwrap();
        assert!(matches!(
            Workspace::open(work.canonicalize().unwrap()),
            Err(Error::UnsafePath)
        ));
        assert_eq!(before, workspace.snapshot().unwrap());
        let mut refused = vec![
            PathBuf::from(r"\\.\C:\foreign"),
            PathBuf::from(r"\\?\UNC\server\share"),
            PathBuf::from(r"\\?\GLOBALROOT\Device\foreign"),
            PathBuf::from("relative"),
        ];
        for suffix in [
            r"\..",
            r"\child.",
            r"\child ",
            r"\child:stream",
            r"\CON",
            r"\COM1",
        ] {
            let mut raw = canonical.as_os_str().to_os_string();
            raw.push(suffix);
            refused.push(PathBuf::from(raw));
        }
        for bad in refused {
            assert!(
                native_catalog_id(&bad).is_err(),
                "unexpected namespace admission"
            );
            assert_eq!(id, native_catalog_id(&services).unwrap());
            assert_eq!(before, workspace.snapshot().unwrap());
        }
        let alias = root.path().join("alias");
        let result = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&alias)
            .arg(&services)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "controlled junction creation failed"
        );
        assert!(native_catalog_id(&alias).is_err());
        let mut raw = root.path().canonicalize().unwrap().into_os_string();
        raw.push(r"\alias");
        assert!(native_catalog_id(Path::new(&raw)).is_err());
        assert_eq!(id, native_catalog_id(&services).unwrap());
        assert_eq!(before, workspace.snapshot().unwrap());
        std::fs::remove_dir(alias).unwrap();
    }
    #[test]
    fn artifact_tag_is_optional_but_bound_to_server_possession() {
        let root = tempfile::tempdir().unwrap();
        let workspace = crate::create_private_workspace(root.path().join("workspace")).unwrap();
        let mut value = record(&workspace);
        let legacy = native_possession_message(&value, "admin", &"a".repeat(64)).unwrap();
        value.artifact_tag = Some("b".repeat(64));
        let first = native_possession_message(&value, "admin", &"a".repeat(64)).unwrap();
        assert_ne!(legacy, first);
        value.artifact_tag = Some("c".repeat(64));
        assert_ne!(
            first,
            native_possession_message(&value, "admin", &"a".repeat(64)).unwrap()
        );
        value.artifact_tag = Some("bad".into());
        assert!(value.validate().is_err());
    }
    fn record(workspace: &Workspace) -> NativeInstance {
        NativeInstance {
            schema_version: 1,
            artifact_tag: None,
            workspace_id: workspace.native_workspace_id().unwrap(),
            services_id: "a".repeat(64),
            instance_id: format!("native-owner-{}", "b".repeat(32)),
            api: "http://127.0.0.1:12345".into(),
        }
    }
    #[test]
    fn discover_under_held_lease_and_reject_foreign_physical_root() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("work");
        let workspace = crate::create_private_workspace(&path).unwrap();
        let value = record(&workspace);
        workspace.publish_native_instance(&value).unwrap();
        assert_eq!(read_native_instance(&path).unwrap(), Some(value.clone()));
        assert!(!native_lease_available(&path).unwrap());
        let other = crate::create_private_workspace(root.path().join("other")).unwrap();
        assert!(other.publish_native_instance(&value).is_err());
        drop(workspace);
        assert!(native_lease_available(&path).unwrap());
    }
    #[test]
    fn malformed_and_alias_records_are_never_fresh() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("work");
        let workspace = crate::create_private_workspace(&path).unwrap();
        let value = record(&workspace);
        workspace.publish_native_instance(&value).unwrap();
        let named = path.join(".service-lasso").join(NAME);
        std::fs::write(&named, b"{\"schemaVersion\":1,\"schemaVersion\":1}").unwrap();
        assert!(read_native_instance(&path).is_err());
        assert!(workspace.publish_native_instance(&value).is_err());
        #[cfg(unix)]
        {
            std::fs::remove_file(&named).unwrap();
            std::os::unix::fs::symlink(root.path().join("foreign"), &named).unwrap();
            assert!(read_native_instance(&path).is_err());
            assert!(workspace.publish_native_instance(&value).is_err());
        }
    }
}
