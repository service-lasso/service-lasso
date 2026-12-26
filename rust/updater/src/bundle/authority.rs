//! Bundle observations use a distinct document and an explicit pre-enrollment.
use super::*;
use crate::Policy;
use lasso_state::{Change, Workspace};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};
pub(super) struct Lease {
    pub workspace: RefCell<Workspace>,
    pub files: super::files::Files,
}
const KEY: &str = "core-bundle-install-v1";
fn is_false(value: &bool) -> bool {
    !*value
}
const ENROLLED: &str = "core-bundle-enrollment-v1";
fn fresh_root(workspace: &Workspace, root: &Path) -> Result<()> {
    ensure!(
        !workspace
            .snapshot()?
            .documents
            .keys()
            .any(|key| key.starts_with("core-bundle-")),
        "bundle authority evidence without sequence journal"
    );
    for entry in std::fs::read_dir(root)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy().to_ascii_lowercase();
        ensure!(
            !name.starts_with(".bundle-") && name != "native-bundles" && name != "bundles",
            "bundle files without sequence journal"
        );
    }
    Ok(())
}
fn marker(authority: &str) -> serde_json::Value {
    serde_json::json!({"schemaVersion":1,"authority":authority})
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Enrollment {
    pub schema_version: u32,
    pub product: String,
    pub bundle_enabled: bool,
    pub policy: Policy,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Journal {
    schema_version: u32,
    authority: String,
    highest: u64,
    observed: Option<Envelope>,
    #[serde(default, skip_serializing_if = "is_false")]
    selection_observed: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    runtime_observed: bool,
}
/// A caller must provide the existing trusted installation root and explicit
/// owner-enrolled bundle policy. This library does not discover/enroll trust.
pub struct Store {
    root: PathBuf,
    pub(super) lease: Rc<Lease>,
    pub(super) trust: Trust,
    enrollment: Enrollment,
    journal: Journal,
    revision: u64,
    blocked: bool,
}
impl Store {
    pub fn open_pre_enrolled(root: &Path, trust: Trust, enrollment: Enrollment) -> Result<Self> {
        ensure!(
            enrollment.schema_version == 1
                && enrollment.product == "service-lasso-core-bundle"
                && enrollment.bundle_enabled,
            "bundle installation not enrolled"
        );
        ensure!(
            root.is_absolute() && root.symlink_metadata()?.is_dir(),
            "existing trusted installation root required"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                root.symlink_metadata()?.mode() & 0o077 == 0,
                "private installation root required"
            );
        }
        let workspace = Workspace::open(root)?;
        let revision = workspace.generation()?;
        let authority = crate::digest(&serde_json::to_vec(&(
            &trust.keys,
            &trust.channel,
            enrollment.schema_version,
            &enrollment.product,
            enrollment.bundle_enabled,
        ))?);
        let persisted = workspace.read(KEY)?;
        let prior = persisted.is_some();
        let journal: Journal = match persisted {
            Some(value) => serde_json::from_value(value)?,
            None => {
                fresh_root(&workspace, root)?;
                Journal {
                    schema_version: 1,
                    authority: authority.clone(),
                    highest: 0,
                    observed: None,
                    selection_observed: false,
                    runtime_observed: false,
                }
            }
        };
        ensure!(
            prior == journal.observed.is_some(),
            "incomplete bundle sequence evidence"
        );
        ensure!(
            journal.schema_version == 1 && journal.authority == authority,
            "bundle enrollment authority changed"
        );
        match &journal.observed {
            Some(envelope) => {
                ensure!(
                    workspace.read(ENROLLED)? == Some(marker(&authority)),
                    "bundle enrollment evidence missing or changed"
                );
                let release = verify(&trust, envelope, false)?;
                ensure!(
                    journal.highest == release.release().sequence,
                    "invalid bundle sequence journal"
                );
            }
            None => ensure!(journal.highest == 0, "missing bundle sequence evidence"),
        }
        ensure!(
            journal.selection_observed == workspace.read(super::selection::KEY)?.is_some(),
            "bundle selection evidence missing or foreign"
        );
        ensure!(
            journal.runtime_observed == workspace.read(super::runtime_custody::KEY)?.is_some(),
            "bundle runtime custody missing or foreign"
        );
        let files = super::files::Files::open(root)?;
        workspace.generation()?;
        Ok(Self {
            root: root.into(),
            lease: Rc::new(Lease {
                workspace: RefCell::new(workspace),
                files,
            }),
            trust,
            enrollment,
            journal,
            revision,
            blocked: false,
        })
    }
    pub(super) fn current(&self) -> Result<()> {
        self.lease.files.check()?;
        let workspace = self.lease.workspace.borrow();
        ensure!(
            !self.blocked && workspace.generation()? == self.revision,
            "reopen bundle installation"
        );
        if let Some(value) = workspace.read(KEY)? {
            ensure!(
                value == serde_json::to_value(&self.journal)?
                    && workspace.read(ENROLLED)? == Some(marker(&self.journal.authority)),
                "bundle authority record changed"
            );
        } else {
            ensure!(
                self.journal.highest == 0 && self.journal.observed.is_none(),
                "bundle authority record missing"
            );
            fresh_root(&workspace, &self.root)?;
        }
        ensure!(
            self.journal.selection_observed == workspace.read(super::selection::KEY)?.is_some(),
            "bundle selection evidence missing or foreign"
        );
        ensure!(
            self.journal.runtime_observed == workspace.read(super::runtime_custody::KEY)?.is_some(),
            "bundle runtime custody missing or foreign"
        );
        Ok(())
    }
    pub(super) fn runtime_write(&mut self, value: serde_json::Value) -> Result<()> {
        self.current()?;
        self.journal.runtime_observed = true;
        self.blocked = true;
        self.revision = self.lease.workspace.borrow_mut().commit(
            self.revision,
            vec![
                Change::put(KEY, serde_json::to_value(&self.journal)?),
                Change::put(super::runtime_custody::KEY, value),
            ],
        )?;
        self.blocked = false;
        Ok(())
    }
    pub(super) fn selection_write(&mut self, value: serde_json::Value) -> Result<()> {
        self.current()?;
        self.journal.selection_observed = true;
        self.blocked = true;
        self.revision = self.lease.workspace.borrow_mut().commit(
            self.revision,
            vec![
                Change::put(KEY, serde_json::to_value(&self.journal)?),
                Change::put(super::selection::KEY, value),
            ],
        )?;
        self.blocked = false;
        Ok(())
    }
    pub(super) fn rollback_policy(&self, release: &Verified, manual: bool) -> Result<bool> {
        self.current()?;
        let verified = verify(&self.trust, release.envelope(), false)?;
        ensure!(
            verified.release() == release.release()
                && verified.release().sequence <= self.journal.highest,
            "prior identity changed"
        );
        Ok(self
            .enrollment
            .policy
            .permits(&verified.release().version, crate::now()?, manual))
    }
    pub(super) fn document(&self, key: &str) -> Result<Option<serde_json::Value>> {
        self.current()?;
        Ok(self.lease.workspace.borrow().read(key)?)
    }
    pub(super) fn persist_documents(&mut self, changes: Vec<Change>) -> Result<()> {
        self.current()?;
        self.blocked = true;
        self.revision = self
            .lease
            .workspace
            .borrow_mut()
            .commit(self.revision, changes)?;
        self.blocked = false;
        Ok(())
    }
    pub fn inspect(&self, envelope: &Envelope) -> Result<Verified> {
        self.current()?;
        let verified = verify_offer(&self.trust, envelope)?;
        let release = verified.release();
        ensure!(
            release.sequence > self.journal.highest
                || release.sequence == self.journal.highest
                    && self
                        .journal
                        .observed
                        .as_ref()
                        .is_some_and(|old| old.payload == envelope.payload),
            "bundle rollback or sequence conflict"
        );
        Ok(verified)
    }
    /// A trusted observation raises the bundle fence even if activation policy
    /// subsequently defers it. The API-image fence is neither read nor changed.
    pub fn observe(&mut self, envelope: &Envelope) -> Result<Verified> {
        let verified = self.inspect(envelope)?;
        if verified.release().sequence > self.journal.highest {
            self.journal.highest = verified.release().sequence;
            self.journal.observed = Some(envelope.clone());
            self.blocked = true;
            self.revision = self.lease.workspace.borrow_mut().commit(
                self.revision,
                vec![
                    Change::put(KEY, serde_json::to_value(&self.journal)?),
                    Change::put(ENROLLED, marker(&self.journal.authority)),
                ],
            )?;
            self.blocked = false;
        }
        Ok(verified)
    }
    pub fn highest_sequence(&self) -> Result<u64> {
        self.current()?;
        Ok(self.journal.highest)
    }
    pub fn permits_activation(&self, release: &Verified, manual: bool) -> Result<bool> {
        self.current()?;
        // Reverify the retained envelope under this store's enrolled authority;
        // a Verified from another caller never carries authority into this store.
        let current = verify(&self.trust, release.envelope(), true)?;
        ensure!(
            current.release() == release.release()
                && self.journal.highest == release.release().sequence
                && self
                    .journal
                    .observed
                    .as_ref()
                    .is_some_and(|e| e.payload == release.envelope().payload),
            "bundle selection identity changed"
        );
        Ok(self
            .enrollment
            .policy
            .permits(&release.release().version, crate::now()?, manual))
    }
}
