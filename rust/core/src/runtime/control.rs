//! Native supervisor discovery and confirmed shutdown admission.
use super::*;
use lasso_state::NativeInstance;
const KEY: &str = "runtime-control-v1";
fn lower_hex(text: &str, size: usize) -> bool {
    text.len() == size
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn validate(workspace: &Workspace) -> Result<Vec<V>> {
    let Some(value) = workspace.read(KEY)? else {
        return Ok(Vec::new());
    };
    ensure!(
        value.as_object().is_some_and(|v| v.len() == 2) && value["schemaVersion"] == 1,
        "invalid native control ledger"
    );
    let rows = value["rows"]
        .as_array()
        .context("invalid native control ledger")?;
    ensure!(rows.len() <= 128, "native control capacity");
    let generation = workspace.generation()?;
    let mut ids = BTreeSet::new();
    for row in rows {
        ensure!(
            row.as_object().is_some_and(|v| v.len() == 6)
                && row["action"] == "shutdown"
                && row["status"] == "accepted"
                && row["requestId"]
                    .as_str()
                    .is_some_and(|s| lower_hex(s, 32) && ids.insert(s.to_string()))
                && row["actor"].as_str().is_some_and(|s| lower_hex(s, 64))
                && row["instanceId"].as_str().is_some_and(|s| s
                    .strip_prefix("native-owner-")
                    .is_some_and(|s| lower_hex(s, 32)))
                && row["revision"].as_u64().is_some_and(|r| r <= generation),
            "invalid native control record"
        );
    }
    Ok(rows.clone())
}
pub fn instance_catalog_id(inventory: &Inventory) -> Result<String> {
    Ok(lasso_state::native_catalog_id(&inventory.root)?)
}

/// Inspect a native terminal checkpoint under its exclusive lease. This performs
/// ordinary journal recovery, never process reconciliation or adoption.
pub fn native_quiescent(path: &Path, services: &Path) -> Result<bool> {
    let workspace = Workspace::open_existing(path)?;
    quiescent_locked(&workspace, path, services)
}
/// Require a real terminal lifecycle document on the captured physical lane.
pub fn native_bound_stopped(
    path: &Path,
    services: &Path,
    expected: &NativeInstance,
) -> Result<bool> {
    expected.validate()?;
    ensure!(
        lasso_state::native_catalog_id(services)? == expected.services_id,
        "native catalog mismatch"
    );
    let workspace = Workspace::open_bound(path, &expected.workspace_id)?;
    bound_stopped_locked(&workspace, path, services, expected)
}
/// Confirm prior retirement under the exact captured workspace lease.
/// Locator absence before acquiring this lease is not completion authority.
pub fn native_bound_retired(
    path: &Path,
    services: &Path,
    expected: &NativeInstance,
) -> Result<bool> {
    expected.validate()?;
    ensure!(
        lasso_state::native_catalog_id(services)? == expected.services_id,
        "native catalog mismatch"
    );
    let workspace = Workspace::open_bound(path, &expected.workspace_id)?;
    Ok(bound_stopped_locked(&workspace, path, services, expected)?
        && workspace.native_instance_retired()?)
}
pub(super) fn bound_stopped_locked(
    workspace: &Workspace,
    path: &Path,
    services: &Path,
    expected: &NativeInstance,
) -> Result<bool> {
    ensure!(
        workspace.native_workspace_id()? == expected.workspace_id
            && lasso_state::native_catalog_id(services)? == expected.services_id,
        "native terminal binding mismatch"
    );
    ensure!(
        workspace.read(super::KEY)?.is_some(),
        "native lifecycle checkpoint required"
    );
    ensure!(
        !lasso_state::read_native_instance(path)?
            .as_ref()
            .is_some_and(|record| record != expected),
        "native terminal locator changed"
    );
    quiescent_locked(workspace, path, services)
}
fn quiescent_locked(workspace: &Workspace, path: &Path, services: &Path) -> Result<bool> {
    validate(workspace)?;
    lasso_state::read_native_instance(path)?;
    let Some(value) = workspace.read(super::KEY)? else {
        let snapshot = workspace.snapshot()?;
        return Ok(snapshot.generation == 0 && snapshot.documents.is_empty());
    };
    let saved: Saved = serde_json::from_value(value)?;
    ensure!(
        saved.root == services.canonicalize()?,
        "native catalog lane mismatch"
    );
    saved.history.verified(workspace)?;
    let restart_settled = restart_doctor::settled(workspace, saved.restart_doctor_epoch)?;
    Ok(restart_settled
        && saved.phase == "stopped"
        && saved.desired.is_empty()
        && saved.owners.is_empty()
        && saved.pending.is_none())
}

/// Prior-reader bridge after a retained verified child has exited. Never adopts
/// processes or removes any user payload, control receipt or foreign locator.
pub fn admit_prior_after_stop(
    path: &Path,
    services: &Path,
    expected: &NativeInstance,
) -> Result<()> {
    expected.validate()?;
    ensure!(
        expected.services_id == lasso_state::native_catalog_id(services)?,
        "native prior catalog mismatch"
    );
    ensure!(
        lasso_state::read_native_instance(path)?.as_ref() == Some(expected),
        "native prior locator mismatch"
    );
    let workspace = Workspace::open_bound(path, &expected.workspace_id)?;
    ensure!(
        bound_stopped_locked(&workspace, path, services, expected)?,
        "native stopped checkpoint required"
    );
    ensure!(
        expected.workspace_id == workspace.native_workspace_id()?
            && expected.services_id == lasso_state::native_catalog_id(services)?,
        "native prior admission binding mismatch"
    );
    workspace.retire_native_instance(expected)?;
    Ok(())
}

impl Runtime {
    /// Normal unwrapped owner cleanup only, under this Runtime's held lease.
    /// An uncertain/foreign checkpoint remains durable for explicit recovery.
    pub fn retire_stopped_instance(&self, expected: &NativeInstance) -> Result<()> {
        ensure!(!self.blocked, "reopen required");
        let unstarted_broker = self.broker_profile
            && self.workspace.read(super::KEY)?.is_none()
            && self.live.is_empty()
            && self.saved.desired.is_empty()
            && self.saved.owners.is_empty()
            && self.saved.pending.is_none()
            && matches!(
                self.workspace.broker_setup_state()?,
                lasso_state::BrokerSetupState::Initialized
            )
            && expected.workspace_id == self.workspace.native_workspace_id()?
            && expected.services_id == instance_catalog_id(&self.inventory)?;
        ensure!(
            lasso_state::read_native_instance(&self.workspace_root)?.as_ref() == Some(expected)
                && !self.workspace.native_instance_pending()?
                && (unstarted_broker
                    || bound_stopped_locked(
                        &self.workspace,
                        &self.workspace_root,
                        &self.inventory.root,
                        expected
                    )?),
            "owned stopped instance required"
        );
        self.workspace.retire_native_instance(expected)?;
        Ok(())
    }
    /// Bind an initialized protected owner to a real stopped lifecycle before supervised publication.
    pub fn prepare_supervised_broker_checkpoint(&mut self) -> Result<()> {
        ensure!(
            self.broker_profile
                && matches!(
                    self.workspace.broker_setup_state()?,
                    lasso_state::BrokerSetupState::Initialized
                ),
            "initialized Broker required"
        );
        if self.workspace.read(super::KEY)?.is_none() {
            ensure!(
                self.live.is_empty()
                    && self.saved.desired.is_empty()
                    && self.saved.owners.is_empty()
                    && self.saved.pending.is_none(),
                "unconfirmed Broker lifecycle"
            );
            self.persist("stopped", None)?;
        }
        Ok(())
    }
    /// Preserve the exact private Broker namespace binding for this lease holder.
    pub fn bind_broker_instance(&mut self, record: &NativeInstance) -> Result<()> {
        ensure!(
            self.broker_profile && record.services_id == instance_catalog_id(&self.inventory)?,
            "Broker locator lane mismatch"
        );
        self.workspace.bind_broker_native(record)?;
        Ok(())
    }
    pub fn publish_supervised_instance(
        &mut self,
        key: &[u8; 32],
        admin: &[u8; 32],
        api: &str,
        prior: Option<&lasso_state::HttpContinuation>,
    ) -> Result<NativeInstance> {
        if let Some(proof) = prior {
            proof.recheck(&self.workspace, &self.inventory.root)?;
        } else {
            ensure!(
                lasso_state::read_native_instance(&self.workspace_root)?.is_none(),
                "unexpected existing locator"
            );
        }
        let id = lasso_state::HttpContinuation::owner_id(
            key,
            admin,
            &self.workspace.native_workspace_id()?,
            &instance_catalog_id(&self.inventory)?,
            api,
        );
        self.publish_instance(&id, api)
    }
    pub fn instance_record(&self, id: &str, api: &str) -> Result<NativeInstance> {
        ensure!(!self.blocked, "reopen required");
        let record = NativeInstance {
            schema_version: 1,
            workspace_id: self.workspace.native_workspace_id()?,
            services_id: instance_catalog_id(&self.inventory)?,
            instance_id: id.into(),
            api: api.into(),
        };
        record.validate()?;
        Ok(record)
    }
    pub fn publish_instance(&mut self, id: &str, api: &str) -> Result<NativeInstance> {
        let record = self.instance_record(id, api)?;
        let outcome = self.workspace.publish_native_instance(&record);
        if outcome.is_err() {
            self.blocked = true;
        }
        outcome?;
        Ok(record)
    }
    fn shutdown_checkpoint_fits(&self, control: &V) -> Result<bool> {
        const RESERVE: usize = 8192;
        let mut current = self.workspace.snapshot()?;
        ensure!(
            current.generation == self.revision,
            "stale native shutdown checkpoint"
        );
        current.generation = u64::MAX;
        current.documents.insert(KEY.into(), control.clone());
        if current.documents.len() > 128
            || serde_json::to_vec(&current)?.len() > lasso_state::MAX_NATIVE_BYTES
        {
            return Ok(false);
        }
        let mut pending = self.saved.clone();
        pending.phase = "stopping".into();
        pending.pending = None;
        pending.desired.clear();
        current
            .documents
            .insert(super::KEY.into(), serde_json::to_value(pending)?);
        if let Some(value) = self.inbox.document()? {
            current.documents.insert(inbox::KEY.into(), value);
        }
        if !self.history.is_empty() {
            current
                .documents
                .insert(history::KEY.into(), serde_json::to_value(&self.history)?);
        }
        if !self.releases.is_empty() || self.workspace.read(releases::RELEASES)?.is_some() {
            current.documents.insert(
                releases::RELEASES.into(),
                serde_json::to_value(&self.releases)?,
            );
        }
        if !self.release_snapshots.is_empty() || self.workspace.read(releases::SNAPSHOTS)?.is_some()
        {
            current.documents.insert(
                releases::SNAPSHOTS.into(),
                serde_json::to_value(&self.release_snapshots)?,
            );
        }
        Ok(current.documents.len() <= 128
            && serde_json::to_vec(&current)?.len().saturating_add(RESERVE)
                <= lasso_state::MAX_NATIVE_BYTES)
    }
    pub fn confirm_shutdown(
        &mut self,
        revision: u64,
        instance: &NativeInstance,
        actor: &str,
        request_id: &str,
    ) -> Result<()> {
        ensure!(
            !self.blocked
                && revision == self.revision
                && lower_hex(actor, 64)
                && lower_hex(request_id, 32),
            "invalid native shutdown binding"
        );
        ensure!(
            lasso_state::read_native_instance(&self.workspace_root)?.as_ref() == Some(instance)
                && instance.workspace_id == self.workspace.native_workspace_id()?
                && instance.services_id == instance_catalog_id(&self.inventory)?,
            "stale native shutdown binding"
        );
        let mut rows = validate(&self.workspace)?;
        ensure!(
            !rows
                .iter()
                .any(|v| v["requestId"] == request_id || v["instanceId"] == instance.instance_id),
            "native shutdown already admitted"
        );
        rows.push(json!({"action":"shutdown","status":"accepted","requestId":request_id,"actor":actor,"instanceId":instance.instance_id,"revision":revision}));
        while rows.len() > 128 {
            rows.remove(0);
        }
        let control = loop {
            let control = json!({"schemaVersion":1,"rows":rows});
            if self.shutdown_checkpoint_fits(&control)? {
                break control;
            }
            ensure!(
                rows.len() > 1,
                "native shutdown reconciliation reserve unavailable"
            );
            rows.remove(0);
        };
        let next = self
            .workspace
            .commit(revision, vec![Change::put(KEY, control)]);
        if next.is_err() {
            self.blocked = true;
        }
        self.revision = next?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (
        tempfile::TempDir,
        std::path::PathBuf,
        std::path::PathBuf,
        std::path::PathBuf,
    ) {
        let root = tempfile::tempdir().unwrap();
        // macOS may spell its existing temporary parent through /var's alias.
        // Resolve only that owned existing parent; production paths stay strict.
        #[cfg(target_os = "macos")]
        let parent = root.path().canonicalize().unwrap();
        #[cfg(not(target_os = "macos"))]
        let parent = root.path().to_path_buf();
        let workspace = parent.join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let services = parent.join("services");
        std::fs::create_dir(&services).unwrap();
        let custodian = parent.join("custodian");
        std::fs::write(&custodian, b"metadata-only fixture, never executed").unwrap();
        (root, workspace, services, custodian)
    }
    #[test]
    fn command_name_requires_explicit_live_custody_before_runtime_open() {
        let (_root, workspace, services, custodian) = fixture();
        let parent = lasso_state::CommandCustody::create(&workspace, &"a".repeat(32)).unwrap();
        assert!(Runtime::open(&workspace, &services, &custodian).is_err());
        assert!(Runtime::open_custody(&workspace, &services, &custodian, false, &parent).is_err());
        let owner =
            lasso_state::CommandCustody::receive(&workspace, &"a".repeat(32), std::process::id())
                .unwrap();
        drop(parent);
        let before = Workspace::open(&workspace).unwrap().snapshot().unwrap();
        let called = std::sync::atomic::AtomicBool::new(false);
        assert!(
            Runtime::open_custody_checked(
                &workspace,
                &services,
                &custodian,
                false,
                &owner,
                |_| -> Result<()> {
                    called.store(true, std::sync::atomic::Ordering::SeqCst);
                    assert!(matches!(
                        Workspace::open(&workspace),
                        Err(lasso_state::Error::Busy)
                    ));
                    anyhow::bail!("linked reader rejected fixture")
                }
            )
            .is_err()
        );
        assert!(called.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(
            before,
            Workspace::open(&workspace).unwrap().snapshot().unwrap()
        );
        let mut runtime =
            Runtime::open_custody(&workspace, &services, &custodian, false, &owner).unwrap();
        runtime.shutdown().unwrap();
        drop(runtime);
        owner.verify().unwrap();
        drop(owner);
        let mut previous = Runtime::open(&workspace, &services, &custodian).unwrap();
        previous.shutdown().unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn valid_pending_publication_is_not_completed_bound_retirement() {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let (_root, workspace, services, custodian) = fixture();
        let mut runtime = Runtime::open(&workspace, &services, &custodian).unwrap();
        let record = runtime
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        runtime.shutdown().unwrap();
        drop(runtime);
        let held = Workspace::open_bound(&workspace, &record.workspace_id).unwrap();
        held.retire_native_instance(&record).unwrap();
        let pending = workspace.join(".service-lasso/native-instance.pending.json");
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&pending)
            .unwrap();
        file.write_all(&serde_json::to_vec(&record).unwrap())
            .unwrap();
        file.sync_all().unwrap();
        drop(file);
        drop(held);
        assert!(
            lasso_state::read_native_instance(&workspace)
                .unwrap()
                .is_none()
        );
        assert!(native_bound_stopped(&workspace, &services, &record).unwrap());
        assert!(!native_bound_retired(&workspace, &services, &record).unwrap());
        std::fs::remove_file(pending).unwrap();
        assert!(native_bound_retired(&workspace, &services, &record).unwrap());
    }
    #[test]
    fn direct_owner_retirement_requires_exact_successful_stopped_checkpoint() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        let record = rt
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        assert!(rt.retire_stopped_instance(&record).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&workspace).unwrap(),
            Some(record.clone())
        );
        rt.shutdown().unwrap();
        let before = rt.workspace.snapshot().unwrap();
        let mut foreign = record.clone();
        foreign.instance_id = format!("native-owner-{}", "f".repeat(32));
        assert!(rt.retire_stopped_instance(&foreign).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&workspace).unwrap(),
            Some(record.clone())
        );
        rt.retire_stopped_instance(&record).unwrap();
        assert!(
            lasso_state::read_native_instance(&workspace)
                .unwrap()
                .is_none()
        );
        assert_eq!(before, rt.workspace.snapshot().unwrap());
        assert!(rt.retire_stopped_instance(&record).is_err());
    }
    #[test]
    fn direct_owner_retirement_cannot_remove_successor_or_uncertain_stop() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        let record = rt
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        rt.shutdown().unwrap();
        let mut successor = record.clone();
        successor.instance_id = format!("native-owner-{}", "e".repeat(32));
        rt.workspace.publish_native_instance(&successor).unwrap();
        assert!(rt.retire_stopped_instance(&record).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&workspace).unwrap(),
            Some(successor)
        );
        drop(rt);
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        let record = rt
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        // Controlled stale-generation fault before shutdown can be confirmed.
        rt.workspace
            .commit(
                rt.revision,
                vec![lasso_state::Change::put(
                    "controlled-shutdown-gap",
                    serde_json::json!({}),
                )],
            )
            .unwrap();
        assert!(rt.shutdown().is_err());
        assert!(rt.retire_stopped_instance(&record).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&workspace).unwrap(),
            Some(record)
        );
    }
    #[test]
    fn prior_admission_removes_only_owned_transient_after_stopped_checkpoint() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        let record = rt
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        assert!(admit_prior_after_stop(&workspace, &services, &record).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&workspace).unwrap(),
            Some(record.clone())
        );
        rt.confirm_shutdown(rt.revision(), &record, &"a".repeat(64), &"b".repeat(32))
            .unwrap();
        rt.shutdown().unwrap();
        drop(rt);
        let before = Workspace::open(&workspace).unwrap().snapshot().unwrap();
        admit_prior_after_stop(&workspace, &services, &record).unwrap();
        assert!(
            lasso_state::read_native_instance(&workspace)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            before,
            Workspace::open(&workspace).unwrap().snapshot().unwrap()
        );
    }
    #[test]
    fn prior_admission_preserves_foreign_and_malformed_metadata() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        let record = rt
            .publish_instance(
                &format!("native-owner-{}", "d".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        rt.shutdown().unwrap();
        drop(rt);
        let bare = workspace.with_file_name("replacement-bare");
        std::fs::create_dir(&bare).unwrap();
        assert!(Workspace::open_bound(&bare, &record.workspace_id).is_err());
        assert!(!bare.join(".service-lasso").exists());
        assert!(Workspace::open_existing(&bare).is_err());
        assert!(!bare.join(".service-lasso").exists());
        let bare = workspace.with_file_name("replacement-empty");
        let empty = lasso_state::create_private_workspace(&bare).unwrap();
        let mut empty_record = record.clone();
        empty_record.workspace_id = empty.native_workspace_id().unwrap();
        empty.publish_native_instance(&empty_record).unwrap();
        drop(empty);
        assert!(native_bound_stopped(&bare, &services, &record).is_err());
        assert!(native_bound_stopped(&bare, &services, &empty_record).is_err());
        assert!(admit_prior_after_stop(&bare, &services, &empty_record).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&bare).unwrap(),
            Some(empty_record)
        );
        let state = Workspace::open(&workspace).unwrap();
        let mut foreign = record.clone();
        foreign.instance_id = format!("native-owner-{}", "f".repeat(32));
        state.publish_native_instance(&foreign).unwrap();
        drop(state);
        assert!(admit_prior_after_stop(&workspace, &services, &record).is_err());
        assert_eq!(
            lasso_state::read_native_instance(&workspace).unwrap(),
            Some(foreign)
        );
        let pending = workspace.join(".service-lasso/native-instance.pending.json");
        let raw = b"{\"foreign\":true}";
        std::fs::write(&pending, raw).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&pending, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(admit_prior_after_stop(&workspace, &services, &record).is_err());
        assert_eq!(std::fs::read(&pending).unwrap(), raw);
    }
    #[test]
    fn free_lease_without_terminal_checkpoint_is_not_quiescence() {
        let (_root, workspace, services, custodian) = fixture();
        let rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        drop(rt);
        assert!(lasso_state::native_lease_available(&workspace).unwrap());
        assert!(!native_quiescent(&workspace, &services).unwrap());
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        rt.shutdown().unwrap();
        drop(rt);
        assert!(native_quiescent(&workspace, &services).unwrap());
    }
    #[test]
    fn admission_rolls_over_after_128_distinct_instances_and_keeps_current_guard() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        for index in 0..140 {
            let instance = rt
                .publish_instance(
                    &format!("native-owner-{index:032x}"),
                    "http://127.0.0.1:12345",
                )
                .unwrap();
            rt.confirm_shutdown(
                rt.revision(),
                &instance,
                &"a".repeat(64),
                &format!("{index:032x}"),
            )
            .unwrap();
            let before = rt.workspace.snapshot().unwrap();
            assert!(
                rt.confirm_shutdown(
                    rt.revision(),
                    &instance,
                    &"a".repeat(64),
                    &format!("{:032x}", index + 1000)
                )
                .is_err()
            );
            assert_eq!(before, rt.workspace.snapshot().unwrap());
        }
        let rows = validate(&rt.workspace).unwrap();
        assert_eq!(rows.len(), 128);
        assert_eq!(rows[0]["instanceId"], format!("native-owner-{:032x}", 12));
        assert_eq!(
            rows.last().unwrap()["instanceId"],
            format!("native-owner-{:032x}", 139)
        );
        rt.shutdown().unwrap();
    }
    #[test]
    fn reconciliation_reserve_refuses_without_persisting_admission() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        let instance = rt
            .publish_instance(
                &format!("native-owner-{}", "b".repeat(32)),
                "http://127.0.0.1:12345",
            )
            .unwrap();
        let size = serde_json::to_vec(&rt.workspace.snapshot().unwrap())
            .unwrap()
            .len();
        let fill: Vec<_> = (0..((lasso_state::MAX_NATIVE_BYTES - size - 2048) / 3903))
            .map(|_| "x".repeat(3900))
            .collect();
        rt.revision = rt
            .workspace
            .commit(rt.revision, vec![Change::put("unrelated", json!(fill))])
            .unwrap();
        let before = rt.workspace.snapshot().unwrap();
        assert!(
            rt.confirm_shutdown(rt.revision(), &instance, &"a".repeat(64), &"c".repeat(32))
                .is_err()
        );
        assert_eq!(before, rt.workspace.snapshot().unwrap());
        assert!(validate(&rt.workspace).unwrap().is_empty());
        rt.shutdown().unwrap();
    }
    #[test]
    fn malformed_pending_is_retained_and_blocks_reopen_before_reconciliation() {
        let (_root, workspace, services, custodian) = fixture();
        let mut rt = Runtime::open(&workspace, &services, &custodian).unwrap();
        rt.shutdown().unwrap();
        drop(rt);
        let pending = workspace.join(".service-lasso/native-instance.pending.json");
        let raw = b"{\"unknown\":true}";
        std::fs::write(&pending, raw).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&pending, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let before = lasso_state::Workspace::open(&workspace)
            .unwrap()
            .snapshot()
            .unwrap();
        assert!(Runtime::open(&workspace, &services, &custodian).is_err());
        assert_eq!(std::fs::read(&pending).unwrap(), raw);
        assert_eq!(
            before,
            lasso_state::Workspace::open(&workspace)
                .unwrap()
                .snapshot()
                .unwrap()
        );
    }
}
