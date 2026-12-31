//! Journal binding for a matched private worker generation.
use super::*;
use lasso_state::NativeInstance;

const KEY: &str = "native-worker-guard-v1";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerGuard {
    schema_version: u8,
    phase: String,
    locator: NativeInstance,
    pub token: String,
    pub identity: Option<String>,
}
impl WorkerGuard {
    fn valid(&self) -> bool {
        let hex = |s: &str| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        self.schema_version == 1
            && matches!(self.phase.as_str(), "pending" | "armed")
            && self.locator.validate().is_ok()
            && hex(&self.token)
            && self.identity.as_deref().is_none_or(hex)
            && (self.phase == "pending" || self.identity.is_some())
    }
}
pub(super) fn recovery_candidate(
    workspace: &Workspace,
    root: &Path,
    inventory: &Inventory,
    active: bool,
) -> Result<Option<(WorkerGuard, lasso_state::WorkerGuardLease)>> {
    let value = workspace.read(KEY)?;
    let locator = lasso_state::read_native_instance(root)?;
    if !active {
        ensure!(
            value.is_none() && locator.is_none() && !workspace.native_instance_pending()?,
            "unadmitted native worker evidence"
        );
        return Ok(None);
    }
    let binding: WorkerGuard =
        serde_json::from_value(value.context("missing worker guard binding")?)?;
    ensure!(
        binding.valid() && binding.phase == "armed",
        "incomplete worker guard binding"
    );
    ensure!(
        locator.as_ref() == Some(&binding.locator) && !workspace.native_instance_pending()?,
        "worker locator mismatch"
    );
    ensure!(
        binding.locator.workspace_id == workspace.native_workspace_id()?
            && binding.locator.services_id == instance_catalog_id(inventory)?,
        "worker guard lane mismatch"
    );
    let held = lasso_state::acquire_worker_guard(
        root,
        &binding.token,
        binding
            .identity
            .as_deref()
            .context("missing guard identity")?,
    )?;
    Ok(Some((binding, held)))
}
fn retire(
    workspace: &mut Workspace,
    root: &Path,
    inventory: &Inventory,
    binding: &WorkerGuard,
    held: &lasso_state::WorkerGuardLease,
    remove_locator: bool,
) -> Result<()> {
    let current: WorkerGuard =
        serde_json::from_value(workspace.read(KEY)?.context("missing worker binding")?)?;
    ensure!(&current == binding, "worker binding changed");
    ensure!(
        workspace.worker_guard_marker()?
            && !workspace.native_instance_pending()?
            && lasso_state::read_native_instance(root)?.as_ref() == Some(&binding.locator),
        "worker retirement binding changed"
    );
    ensure!(
        binding.locator.workspace_id == workspace.native_workspace_id()?
            && binding.locator.services_id == instance_catalog_id(inventory)?,
        "worker retirement lane changed"
    );
    if remove_locator {
        workspace.retire_native_instance(&binding.locator)?;
    }
    workspace.remove_worker_guard(
        &binding.token,
        binding
            .identity
            .as_deref()
            .context("missing guard identity")?,
        held,
    )?;
    workspace.commit(workspace.generation()?, vec![Change::delete(KEY)])?;
    workspace.end_worker_guards()?;
    Ok(())
}
pub(super) fn retire_recovered(
    workspace: &mut Workspace,
    root: &Path,
    inventory: &Inventory,
    binding: &WorkerGuard,
    held: &lasso_state::WorkerGuardLease,
) -> Result<()> {
    retire(workspace, root, inventory, binding, held, false)
}
impl Runtime {
    fn write_worker_guard(&mut self, binding: &WorkerGuard) -> Result<()> {
        ensure!(binding.valid(), "invalid worker guard binding");
        let next = self.workspace.commit(
            self.revision,
            vec![Change::put(KEY, serde_json::to_value(binding)?)],
        );
        if next.is_err() {
            self.blocked = true;
        }
        self.revision = next?;
        Ok(())
    }
    fn worker_guard(&self) -> Result<Option<WorkerGuard>> {
        self.workspace
            .read(KEY)?
            .map(|value| {
                let binding: WorkerGuard = serde_json::from_value(value)?;
                ensure!(binding.valid(), "invalid worker guard binding");
                Ok(binding)
            })
            .transpose()
    }
    /// Record pending before any worker can spawn. A failed transition stays pending.
    pub fn prepare_worker_guard(
        &mut self,
        locator: &NativeInstance,
        token: String,
    ) -> Result<WorkerGuard> {
        ensure!(!self.blocked, "reopen required");
        locator.validate()?;
        ensure!(
            locator.workspace_id == self.workspace.native_workspace_id()?
                && locator.services_id == instance_catalog_id(&self.inventory)?,
            "worker guard lane mismatch"
        );
        let prior = if let Some(existing) = self.worker_guard()? {
            ensure!(
                existing.phase == "armed" && existing.locator == *locator,
                "worker guard transition incomplete"
            );
            let held = lasso_state::acquire_worker_guard(
                &self.workspace_root,
                &existing.token,
                existing
                    .identity
                    .as_deref()
                    .context("missing prior guard identity")?,
            )?;
            Some((existing, held))
        } else {
            None
        };
        let named = lasso_state::read_native_instance(&self.workspace_root)?;
        ensure!(
            named.as_ref().is_none_or(|current| current == locator),
            "worker locator mismatch"
        );
        let mut binding = WorkerGuard {
            schema_version: 1,
            phase: "pending".into(),
            locator: locator.clone(),
            token,
            identity: None,
        };
        self.workspace.begin_worker_guards()?;
        self.write_worker_guard(&binding)?;
        if let Some((old, held)) = prior {
            self.workspace.remove_worker_guard(
                &old.token,
                old.identity
                    .as_deref()
                    .context("missing prior guard identity")?,
                &held,
            )?;
        }
        binding.identity = match self.workspace.create_worker_guard(&binding.token) {
            Ok(id) => Some(id),
            Err(error) => {
                self.blocked = true;
                return Err(error.into());
            }
        };
        self.write_worker_guard(&binding)?;
        Ok(binding)
    }
    /// Retire only after owned shutdown and after the caller has waited for the worker.
    pub fn retire_stopped_worker_instance(&mut self, expected: &NativeInstance) -> Result<()> {
        ensure!(!self.blocked, "reopen required");
        ensure!(
            super::control::bound_stopped_locked(
                &self.workspace,
                &self.workspace_root,
                &self.inventory.root,
                expected
            )?,
            "stopped checkpoint required"
        );
        let (binding, held) =
            recovery_candidate(&self.workspace, &self.workspace_root, &self.inventory, true)?
                .context("missing worker guard")?;
        ensure!(binding.locator == *expected, "stale worker retirement");
        retire(
            &mut self.workspace,
            &self.workspace_root,
            &self.inventory,
            &binding,
            &held,
            true,
        )?;
        self.revision = self.workspace.generation()?;
        Ok(())
    }
    /// Reconcile desired effects only after the resumed owner's worker is armed.
    pub fn finish_supervised_reconciliation(&mut self, expected: &NativeInstance) -> Result<()> {
        ensure!(self.deferred_reconciliation, "no deferred reconciliation");
        let binding = self.worker_guard()?.context("missing worker guard")?;
        ensure!(
            binding.phase == "armed" && binding.locator == *expected,
            "unarmed worker guard"
        );
        ensure!(
            lasso_state::read_native_instance(&self.workspace_root)?.as_ref() == Some(expected),
            "supervised locator changed"
        );
        ensure!(
            matches!(
                lasso_state::acquire_worker_guard(
                    &self.workspace_root,
                    &binding.token,
                    binding
                        .identity
                        .as_deref()
                        .context("missing guard identity")?
                ),
                Err(lasso_state::Error::Busy)
            ),
            "worker guard not held"
        );
        self.finish_startup_reconciliation()?;
        self.deferred_reconciliation = false;
        Ok(())
    }
    /// The caller must first verify the spawned worker's exact guard acknowledgment.
    pub fn arm_worker_guard(&mut self, pending: &WorkerGuard) -> Result<()> {
        ensure!(
            pending.phase == "pending"
                && pending.identity.is_some()
                && self.worker_guard()?.as_ref() == Some(pending),
            "stale worker guard transition"
        );
        let identity = pending
            .identity
            .as_deref()
            .context("missing worker guard identity")?;
        ensure!(
            matches!(
                lasso_state::acquire_worker_guard(&self.workspace_root, &pending.token, identity),
                Err(lasso_state::Error::Busy)
            ),
            "worker guard not held"
        );
        let mut armed = pending.clone();
        armed.phase = "armed".into();
        self.write_worker_guard(&armed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_and_armed_require_exact_held_guard() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"fixture").unwrap();
        let mut runtime = Runtime::open(&workspace, &services, &custodian).unwrap();
        let locator = NativeInstance {
            schema_version: 1,
            workspace_id: runtime.workspace.native_workspace_id().unwrap(),
            services_id: instance_catalog_id(&runtime.inventory).unwrap(),
            instance_id: format!("native-owner-{}", "a".repeat(32)),
            api: "http://127.0.0.1:12345".into(),
        };
        let pending = runtime
            .prepare_worker_guard(&locator, "a".repeat(64))
            .unwrap();
        assert!(runtime.arm_worker_guard(&pending).is_err());
        let held = lasso_state::acquire_worker_guard(
            &workspace,
            &pending.token,
            pending.identity.as_deref().unwrap(),
        )
        .unwrap();
        runtime.arm_worker_guard(&pending).unwrap();
        assert!(runtime.arm_worker_guard(&pending).is_err());
        drop(held);
        let replacement = runtime
            .prepare_worker_guard(&locator, "b".repeat(64))
            .unwrap();
        assert!(runtime.arm_worker_guard(&pending).is_err());
        assert!(
            runtime
                .prepare_worker_guard(&locator, "c".repeat(64))
                .is_err()
        );
        assert_eq!(runtime.worker_guard().unwrap(), Some(replacement));
    }
    #[test]
    fn pending_guard_refuses_reopen_without_changing_evidence() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        drop(lasso_state::create_private_workspace(&workspace).unwrap());
        let services = root.path().join("services");
        std::fs::create_dir(&services).unwrap();
        let custodian = root.path().join("custodian");
        std::fs::write(&custodian, b"fixture").unwrap();
        let mut runtime = Runtime::open(&workspace, &services, &custodian).unwrap();
        let locator = NativeInstance {
            schema_version: 1,
            workspace_id: runtime.workspace.native_workspace_id().unwrap(),
            services_id: instance_catalog_id(&runtime.inventory).unwrap(),
            instance_id: format!("native-owner-{}", "a".repeat(32)),
            api: "http://127.0.0.1:12345".into(),
        };
        runtime
            .prepare_worker_guard(&locator, "d".repeat(64))
            .unwrap();
        drop(runtime);
        let state = workspace.join(".service-lasso/native-state/state.json");
        let before = std::fs::read(&state).unwrap();
        assert!(Runtime::open(&workspace, &services, &custodian).is_err());
        assert_eq!(std::fs::read(&state).unwrap(), before);
        let marker = workspace.join(".service-lasso/native-state/native-worker-guard-active");
        std::fs::remove_file(marker).unwrap();
        assert!(Runtime::open(&workspace, &services, &custodian).is_err());
        assert_eq!(std::fs::read(state).unwrap(), before);
    }
}
