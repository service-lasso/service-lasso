//! Consumed direct Runtime owner; development tests only, never an API adapter.
use super::*;
use std::os::unix::fs::DirBuilderExt;

fn fresh_directory(parent: &Path, name: &str) -> Result<PathBuf> {
    part(name)?;
    let path = parent.join(name);
    match fs::DirBuilder::new().mode(0o700).create(&path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    plain(&path, true)?;
    Ok(path)
}
pub(super) struct Writer {
    runtime: Runtime,
    selected: selected::Selected,
    stage: stage::Stage,
    record: ledger::Record,
    parent: PathBuf,
}
pub(super) struct Committed {
    pub(super) trial_used: bool,
    pub(super) runtime: Runtime,
    pub(super) stage: stage::Stage,
    pub(super) record: ledger::Record,
    pub(super) parent: PathBuf,
}
impl Committed {
    pub(super) fn verify(&mut self) -> Result<()> {
        ensure!(
            self.runtime.blocked,
            "ordinary Runtime cannot own generated selection"
        );
        ledger::committed_owner(
            &self.runtime.workspace,
            &self.record,
            &mut self.stage,
            &self.parent,
        )
    }
}
impl Writer {
    pub(super) fn prepare(
        mut runtime: Runtime,
        claim: ledger::Claim,
        mut authorize: impl FnMut() -> Result<()>,
    ) -> Result<Self> {
        ensure!(
            !runtime.blocked
                && !runtime.broker_profile
                && runtime.broker.is_none()
                && runtime.live.is_empty()
                && runtime.retry.is_empty()
                && runtime.failed_launches.is_empty()
                && runtime.setup_task.is_none()
                && runtime.saved.desired.is_empty()
                && runtime.saved.suspended.is_empty()
                && runtime.saved.owners.is_empty()
                && runtime.saved.pending.is_none()
                && runtime.saved.installed.is_empty()
                && runtime.saved.data_paths.is_empty()
                && runtime.saved.launches.is_empty()
                && runtime.saved.receipts.is_empty()
                && runtime.saved.audit.is_empty()
                && runtime.saved.attempts.is_empty()
                && runtime.saved.selections.is_empty()
                && runtime.saved.retired_segments.is_empty()
                && runtime.saved.restart_doctor_epoch.is_none()
                && runtime.saved.metrics_epoch.is_none()
                && runtime.saved.actions_epoch.is_none()
                && runtime.saved.inbox_epoch.is_none()
                && runtime.saved.queue.is_none()
                && runtime.saved.login_audit.is_none(),
            "fresh direct writer owner required"
        );
        let snapshot = runtime.workspace.snapshot()?;
        ensure!(
            snapshot.documents.len() == 1
                && snapshot.documents.contains_key(KEY)
                && snapshot.minimum_reader_version() <= 2,
            "fresh writer readers required"
        );
        let manifest = runtime
            .inventory
            .services
            .get(&claim.service)
            .context("writer service missing")?;
        ensure!(
            crate::provider::selected(manifest, &runtime.inventory.services)?.is_none(),
            "provider writer unsupported"
        );
        ensure!(
            claim.valid()
                && claim.current()
                && claim.workspace == runtime.workspace.native_workspace_id()?
                && claim.generation == runtime.revision
                && claim.generation == snapshot.generation
                && claim.catalog == runtime.inventory.digest
                && claim.definition
                    == hash(&serde_json::to_vec(&(
                        "generated-config-definition-v1",
                        manifest
                    ))?),
            "writer claim changed"
        );
        runtime.inventory.verify_lock()?;
        authorize()?;
        ensure!(claim.current(), "writer claim expired");
        let run = fresh_directory(&runtime.base, "run")?;
        let parent = fresh_directory(&run, &claim.service)?;
        ensure!(
            fs::read_dir(&parent)?.next().is_none(),
            "fresh generated parent required"
        );
        let target = ledger::target(&claim)?;
        let selected = selected::Selected::reserve(manifest, &parent.join(&target))?;
        selected.verify(manifest, &parent.join(&target))?;
        authorize()?;
        ensure!(claim.current(), "writer claim expired");
        let mut stage = stage::Stage::write(stage::absolute(&parent)?, selected.config())?;
        // No ordinary Runtime method may persist the stale pre-marker Saved after this point.
        runtime.blocked = true;
        runtime.workspace.enter_development_reconciliation()?;
        let record = ledger::prepare_selected(
            &mut runtime.workspace,
            claim,
            &mut stage,
            &parent,
            &selected,
            authorize,
        )?;
        Ok(Self {
            runtime,
            selected,
            stage,
            record,
            parent,
        })
    }
    pub(super) fn into_committed(mut self) -> Result<Committed> {
        ensure!(
            self.runtime.blocked,
            "ordinary Runtime cannot own generated selection"
        );
        ledger::committed_owner(
            &self.runtime.workspace,
            &self.record,
            &mut self.stage,
            &self.parent,
        )?;
        let Self {
            runtime,
            stage,
            selected,
            record,
            parent,
        } = self;
        drop(selected);
        let mut committed = Committed {
            trial_used: false,
            runtime,
            stage,
            record,
            parent,
        };
        committed.verify()?;
        Ok(committed)
    }
    pub(super) fn publish(&mut self, authorize: impl FnOnce() -> Result<()>) -> Result<()> {
        ledger::publish_selected(
            &self.runtime.workspace,
            &self.record,
            &mut self.stage,
            &self.parent,
            &self.selected,
            authorize,
        )
    }
    pub(super) fn complete(&mut self, authorize: impl FnOnce() -> Result<()>) -> Result<()> {
        self.record = ledger::complete_selected(
            &mut self.runtime.workspace,
            &self.record,
            &mut self.stage,
            &self.parent,
            &self.selected,
            authorize,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    struct Root(Option<tempfile::TempDir>);
    impl Root {
        fn new() -> Self {
            let r = tempfile::tempdir().unwrap();
            fs::set_permissions(r.path(), fs::Permissions::from_mode(0o700)).unwrap();
            Self(Some(r))
        }
        fn path(&self) -> &Path {
            self.0.as_ref().unwrap().path()
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            if std::thread::panicking()
                && let Some(r) = self.0.take()
            {
                eprintln!(
                    "Retained failed consumed Runtime writer {}",
                    r.keep().display()
                );
            }
        }
    }
    fn image(root: &Path) -> BTreeMap<PathBuf, V> {
        fn walk(root: &Path, path: &Path, rows: &mut BTreeMap<PathBuf, V>) {
            let m = fs::symlink_metadata(path).unwrap();
            rows.insert(
                path.strip_prefix(root).unwrap().into(),
                json!([
                    m.dev(),
                    m.ino(),
                    m.mode(),
                    m.nlink(),
                    m.uid(),
                    m.gid(),
                    m.len(),
                    m.mtime(),
                    m.mtime_nsec(),
                    m.ctime(),
                    m.ctime_nsec(),
                    if m.is_file() {
                        hash(&fs::read(path).unwrap())
                    } else {
                        String::new()
                    }
                ]),
            );
            if m.is_dir() {
                for entry in fs::read_dir(path).unwrap() {
                    walk(root, &entry.unwrap().path(), rows);
                }
            }
        }
        let mut rows = BTreeMap::new();
        walk(root, root, &mut rows);
        rows
    }
    fn fixture(root: &Path) -> (Runtime, ledger::Claim, PathBuf, TcpListener) {
        fixture_with_health(root, false)
    }
    fn fixture_with_health(
        root: &Path,
        health: bool,
    ) -> (Runtime, ledger::Claim, PathBuf, TcpListener) {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        if health {
            let mut marker = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(root.join("generated-health-fixture"))
                .unwrap();
            std::io::Write::write_all(&mut marker, b"generated-health-fixture-v1\n").unwrap();
            marker.sync_all().unwrap();
            fs::DirBuilder::new()
                .mode(0o700)
                .create(root.join("fixed-health-events"))
                .unwrap();
        }
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        fs::set_permissions(&work, fs::Permissions::from_mode(0o700)).unwrap();
        let catalog = root.join("catalog");
        fs::create_dir(&catalog).unwrap();
        fs::create_dir(catalog.join("demo")).unwrap();
        let (preferred, next) = (0..128)
            .find_map(|_| {
                let preferred = TcpListener::bind(("127.0.0.1", 0)).ok()?;
                let port = preferred.local_addr().ok()?.port();
                let next = TcpListener::bind(("127.0.0.1", port.checked_add(1)?)).ok()?;
                Some((preferred, next))
            })
            .expect("private adjacent writer ports");
        let port = preferred.local_addr().unwrap().port();
        let mut manifest = json!({"id":"demo","name":"Demo","endpoints":[{"id":"web","label":"Web","kind":"network","direction":"inbound","bind":"127.0.0.1","exposure":"local","transport":"tcp","protocol":"http","port":{"strategy":"preferred","default":port,"range":{"start":port,"end":port+1}}}],"config":{"files":[{"path":"settings/root","content":"${SERVICE_ROOT}"},{"path":"settings/port","content":"${endpoint.web.port}"}]}});
        if health {
            manifest["healthchecks"] = json!([{"type":"http","url":"http://127.0.0.1:${endpoint.web.port}/health","timeout":400,"interval":20,"retries":5}]);
        }
        fs::write(
            catalog.join("demo/service.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let admitted = std::cell::Cell::new(false);
        let exe = std::env::current_exe().unwrap();
        let custodian = if health {
            ledger::exchange::trial::companion(&exe).unwrap()
        } else {
            exe
        };
        let (runtime, ()) =
            Runtime::open_checked(&work, &catalog, &custodian, false, |rt: &Runtime| {
                assert!(rt.live.is_empty());
                admitted.set(true);
                Ok(((), commands::Coverage::default()))
            })
            .unwrap();
        assert!(admitted.get());
        let claim = ledger::Claim {
            operation: format!("generated-config-operation-{}", "a".repeat(32)),
            actor: "b".repeat(64),
            workspace: runtime.workspace.native_workspace_id().unwrap(),
            generation: runtime.revision,
            service: "demo".into(),
            catalog: runtime.inventory.digest.clone(),
            definition: hash(
                &serde_json::to_vec(&(
                    "generated-config-definition-v1",
                    &runtime.inventory.services["demo"],
                ))
                .unwrap(),
            ),
            expires_at: (chrono::Utc::now() + chrono::Duration::minutes(1))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        };
        drop(next);
        (runtime, claim, work, preferred)
    }
    #[test]
    fn generated_fallback_and_reconciled_preferred_have_actual_fixed_health_without_runtime_admission()
     {
        use ledger::exchange::trial::Trial;
        let root = Root::new();
        let (runtime, claim, work, preferred) = fixture_with_health(root.path(), true);
        let expected = preferred.local_addr().unwrap();
        let source = fs::read(root.path().join("catalog/demo/service.json")).unwrap();
        let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
        writer.publish(|| Ok(())).unwrap();
        writer.complete(|| Ok(())).unwrap();
        let committed = writer.into_committed().unwrap();
        let parent = committed.parent.clone();
        let target = committed.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
            .as_str()
            .unwrap()
            .to_owned();
        let prior = committed
            .runtime
            .workspace
            .read("generated-config-v1")
            .unwrap()
            .unwrap();
        let physical = image(&parent.join(&target));
        let native = image(&work);
        let trial = Trial::fresh(committed)
            .unwrap()
            .run(|| {
                assert!(TcpListener::bind(("127.0.0.1", expected.port() + 1)).is_err());
                Ok(())
            })
            .unwrap();
        assert!(image(&work) == native && image(&parent.join(&target)) == physical);
        assert!(
            TcpListener::bind(expected).is_err(),
            "trial must not disturb original preferred listener"
        );
        let mut committed = trial.fresh_owner().unwrap();
        assert!(committed.trial_used && committed.runtime.blocked);
        drop(preferred);
        let claim = exchange_claim(&mut committed, expected);
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        prepared.exchange(|| Ok(()), |_| {}).unwrap();
        prepared.commit(|| Ok(())).unwrap();
        let native = image(&work);
        let physical = image(&parent.join(&target));
        let trial = Trial::reconciled(prepared)
            .unwrap()
            .run(|| {
                assert!(TcpListener::bind(expected).is_err());
                Ok(())
            })
            .unwrap();
        assert!(image(&work) == native && image(&parent.join(&target)) == physical);
        assert_eq!(
            fs::read(root.path().join("catalog/demo/service.json")).unwrap(),
            source
        );
        let mut ports = fs::read_dir(root.path().join("fixed-health-events"))
            .unwrap()
            .map(|entry| {
                fs::read_to_string(entry.unwrap().path())
                    .unwrap()
                    .trim()
                    .parse::<u16>()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        ports.sort_unstable();
        assert_eq!(ports, [expected.port(), expected.port() + 1]);
        drop(trial);
        let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        assert_eq!(
            workspace.read("generated-config-v1").unwrap().unwrap(),
            prior
        );
        ledger::exchange::inspect(&workspace, &parent).unwrap();
        assert!(Workspace::open_existing(&work).is_err());
    }
    #[test]
    fn fixed_health_trial_refuses_final_authority_source_identity_and_selection_drift_before_child()
    {
        use ledger::exchange::trial::Trial;
        for fault in ["denied", "file", "source", "events", "selection", "stale"] {
            let root = Root::new();
            let (runtime, claim, work, preferred) = fixture_with_health(root.path(), true);
            let port = preferred.local_addr().unwrap().port();
            let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
            writer.publish(|| Ok(())).unwrap();
            writer.complete(|| Ok(())).unwrap();
            let mut committed = writer.into_committed().unwrap();
            let target =
                committed.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
                    .as_str()
                    .unwrap()
                    .to_owned();
            let file = committed.parent.join(target).join("settings/port");
            let foreign = if fault == "selection" {
                Some(TcpListener::bind(("127.0.0.1", port + 1)).unwrap())
            } else {
                None
            };
            if fault == "stale" {
                let generation = committed.runtime.workspace.generation().unwrap();
                committed
                    .runtime
                    .workspace
                    .commit(
                        generation,
                        vec![Change::put("foreign-test-fault", json!(true))],
                    )
                    .unwrap();
            }
            let before = image(&work);
            if matches!(fault, "selection" | "stale") {
                assert!(Trial::fresh(committed).is_err());
            } else {
                let trial = Trial::fresh(committed).unwrap();
                assert!(
                    trial
                        .run(|| {
                            match fault {
                                "denied" => anyhow::bail!("fixed actor denied"),
                                "file" => {
                                    fs::write(&file, b"deliberately changed").unwrap();
                                }
                                "source" => {
                                    let path = root.path().join("catalog/demo/service.json");
                                    let mut source: V =
                                        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                                    source["name"] = json!("changed source");
                                    fs::write(path, serde_json::to_vec(&source).unwrap()).unwrap();
                                }
                                "events" => {
                                    let events = root.path().join("fixed-health-events");
                                    fs::rename(&events, root.path().join("original-health-events"))
                                        .unwrap();
                                    fs::DirBuilder::new().mode(0o700).create(events).unwrap();
                                }
                                _ => unreachable!(),
                            }
                            Ok(())
                        })
                        .is_err()
                );
            }
            // The explicit fault is outside native state, except the already
            // snapshotted stale-generation control; no trial may write it again.
            if fault != "file" {
                assert!(image(&work) == before);
            } else {
                assert_eq!(fs::read(&file).unwrap(), b"deliberately changed");
            }
            assert_eq!(
                fs::read_dir(root.path().join("fixed-health-events"))
                    .unwrap()
                    .count(),
                0
            );
            if fault == "events" {
                assert_eq!(
                    fs::read_dir(root.path().join("original-health-events"))
                        .unwrap()
                        .count(),
                    0
                );
            }
            drop(foreign);
        }
    }
    #[test]
    fn fixed_health_trial_expiry_and_once_only_entry_preserve_normal_guard() {
        use ledger::exchange::trial::Trial;
        for expire in [false, true] {
            let root = Root::new();
            let (runtime, mut claim, work, _preferred) = fixture_with_health(root.path(), true);
            let expiry = chrono::Utc::now() + chrono::Duration::seconds(5);
            if expire {
                claim.expires_at = expiry.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            }
            let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
            writer.publish(|| Ok(())).unwrap();
            writer.complete(|| Ok(())).unwrap();
            let trial = Trial::fresh(writer.into_committed().unwrap()).unwrap();
            let before = image(&work);
            if expire {
                assert!(
                    trial
                        .run(|| {
                            while chrono::Utc::now() <= expiry {
                                thread::sleep(Duration::from_millis(5));
                            }
                            Ok(())
                        })
                        .is_err()
                );
                assert_eq!(
                    fs::read_dir(root.path().join("fixed-health-events"))
                        .unwrap()
                        .count(),
                    0
                );
            } else {
                let trial = trial.run(|| Ok(())).unwrap();
                let committed = trial.fresh_owner().unwrap();
                assert!(committed.runtime.blocked && committed.trial_used);
                assert!(Trial::fresh(committed).is_err());
                assert_eq!(
                    fs::read_dir(root.path().join("fixed-health-events"))
                        .unwrap()
                        .count(),
                    1
                );
            }
            assert!(image(&work) == before);
        }
    }
    #[test]
    fn fixed_health_trial_never_admits_only_prepared_reconciliation() {
        use ledger::exchange::trial::Trial;
        let root = Root::new();
        let (runtime, claim, work, preferred) = fixture_with_health(root.path(), true);
        let expected = preferred.local_addr().unwrap();
        let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
        writer.publish(|| Ok(())).unwrap();
        writer.complete(|| Ok(())).unwrap();
        let mut committed = writer.into_committed().unwrap();
        drop(preferred);
        let claim = exchange_claim(&mut committed, expected);
        let prepared = ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        let before = image(&work);
        assert!(Trial::reconciled(prepared).is_err());
        assert!(image(&work) == before);
        assert_eq!(
            fs::read_dir(root.path().join("fixed-health-events"))
                .unwrap()
                .count(),
            0
        );
    }
    #[test]
    fn consumed_runtime_keeps_lease_and_blocks_ordinary_recovery_after_completed_writer() {
        let root = Root::new();
        let (runtime, claim, work, preferred) = fixture(root.path());
        let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
        assert!(writer.runtime.blocked);
        let selected_address = writer.selected.addresses()[0];
        assert_eq!(
            selected_address.port(),
            preferred.local_addr().unwrap().port() + 1
        );
        assert!(TcpListener::bind(selected_address).is_err());
        assert!(lasso_state::Workspace::open_existing(&work).is_err());
        assert!(writer.runtime.persist("ordinary", None).is_err());
        writer.publish(|| Ok(())).unwrap();
        writer.complete(|| Ok(())).unwrap();
        let target = writer.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            fs::read_to_string(writer.parent.join(&target).join("settings/root")).unwrap(),
            writer.parent.join(&target).to_str().unwrap()
        );
        assert!(ledger::load(&writer.runtime.workspace).unwrap().is_some());
        assert_eq!(
            fs::read_to_string(writer.parent.join(&target).join("settings/port")).unwrap(),
            selected_address.port().to_string()
        );
        drop(writer);
        let before = image(&work);
        assert!(
            Runtime::open(
                &work,
                &root.path().join("catalog"),
                &std::env::current_exe().unwrap()
            )
            .is_err()
        );
        assert!(image(&work) == before);
        assert!(TcpListener::bind(selected_address).is_ok());
        assert!(lasso_state::Workspace::open_existing_development_reconciliation(&work).is_ok());
    }
    #[test]
    fn an_existing_configured_selection_is_never_adopted_or_rewritten() {
        let root = Root::new();
        let (mut runtime, mut claim, work, _preferred) = fixture(root.path());
        runtime
            .saved
            .data_paths
            .insert("demo".into(), "prior-generation".into());
        runtime.persist("configured", None).unwrap();
        claim.generation = runtime.revision;
        let before = image(&work);
        assert!(Writer::prepare(runtime, claim, || Ok(())).is_err());
        assert!(image(&work) == before);
        let workspace = Workspace::open_existing(&work).unwrap();
        assert_eq!(
            workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"],
            "prior-generation"
        );
        assert!(workspace.read("generated-config-v1").unwrap().is_none());
    }
    #[test]
    fn denied_or_foreign_parent_never_prepares_native_intent() {
        for foreign in [false, true] {
            let root = Root::new();
            let (runtime, claim, work, _preferred) = fixture(root.path());
            let before = runtime.workspace.snapshot().unwrap();
            let parent = runtime.base.join("run/demo");
            if foreign {
                fs::create_dir_all(&parent).unwrap();
                fs::write(parent.join("foreign"), b"preserve").unwrap();
            }
            assert!(
                Writer::prepare(runtime, claim, || {
                    ensure!(foreign, "denied");
                    Ok(())
                })
                .is_err()
            );
            let workspace = Workspace::open_existing(&work).unwrap();
            assert!(workspace.snapshot().unwrap() == before);
            if foreign {
                assert_eq!(fs::read(parent.join("foreign")).unwrap(), b"preserve");
            } else {
                assert!(!parent.exists());
            }
        }
    }
    #[test]
    fn recorded_inspection_never_admits_rewrites_replacements_links_or_special_files() {
        use std::os::unix::{fs::symlink, net::UnixListener};
        for case in [
            "same-bytes",
            "directory",
            "parent",
            "extra",
            "redirect",
            "hardlink",
            "fifo",
            "socket",
        ] {
            let root = Root::new();
            let (runtime, claim, work, _preferred) = fixture(root.path());
            let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
            writer.publish(|| Ok(())).unwrap();
            writer.complete(|| Ok(())).unwrap();
            let parent = writer.parent.clone();
            let target = writer.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
                .as_str()
                .unwrap()
                .to_owned();
            drop(writer);
            let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
            let before = image(root.path());
            let mut inspection = ledger::Inspection::open(&workspace, &parent).unwrap();
            assert_eq!(inspection.outcome(), "committed");
            inspection.verify().unwrap();
            assert!(image(root.path()) == before);
            let accepted = parent.join(target);
            let file = accepted.join("settings/port");
            let mut socket = None;
            match case {
                "same-bytes" => fs::write(&file, fs::read(&file).unwrap()).unwrap(),
                "directory" => {
                    let prior = root.path().join("retained-settings");
                    fs::rename(accepted.join("settings"), &prior).unwrap();
                    fs::create_dir(accepted.join("settings")).unwrap();
                    fs::set_permissions(
                        accepted.join("settings"),
                        fs::Permissions::from_mode(0o700),
                    )
                    .unwrap();
                    for leaf in ["port", "root"] {
                        fs::copy(prior.join(leaf), accepted.join("settings").join(leaf)).unwrap();
                    }
                }
                "parent" => {
                    fs::rename(&parent, work.join("retained-parent")).unwrap();
                    fs::create_dir(&parent).unwrap();
                    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
                }
                "extra" => fs::write(accepted.join("foreign"), b"preserve").unwrap(),
                "hardlink" => fs::hard_link(&file, root.path().join("retained-alias")).unwrap(),
                _ => {
                    let prior = root.path().join("retained-file");
                    fs::rename(&file, &prior).unwrap();
                    match case {
                        "redirect" => symlink(&prior, &file).unwrap(),
                        "socket" => {
                            use std::os::fd::AsRawFd;
                            let parent = fs::File::open(file.parent().unwrap()).unwrap();
                            socket = Some(
                                UnixListener::bind(format!(
                                    "/proc/self/fd/{}/port",
                                    parent.as_raw_fd()
                                ))
                                .unwrap(),
                            );
                        }
                        "fifo" => {
                            use std::os::unix::ffi::OsStrExt;
                            unsafe extern "C" {
                                fn mkfifo(path: *const std::ffi::c_char, mode: u32) -> i32;
                            }
                            let path = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
                            assert_eq!(unsafe { mkfifo(path.as_ptr(), 0o600) }, 0);
                        }
                        _ => unreachable!(),
                    }
                }
            }
            let before = image(root.path());
            assert!(inspection.verify().is_err(), "late {case}");
            assert!(
                ledger::Inspection::open(&workspace, &parent).is_err(),
                "{case}"
            );
            assert!(image(root.path()) == before, "{case}");
            drop(socket);
        }
    }
    #[test]
    fn committed_conversion_releases_only_original_ports_and_keeps_native_custody() {
        let root = Root::new();
        let (runtime, claim, work, _preferred) = fixture(root.path());
        let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
        writer.publish(|| Ok(())).unwrap();
        writer.complete(|| Ok(())).unwrap();
        let address = writer.selected.addresses()[0];
        assert!(TcpListener::bind(address).is_err());
        let before = writer.runtime.workspace.snapshot().unwrap();
        let mut committed = writer.into_committed().unwrap();
        let listener = TcpListener::bind(address).expect("completed reservation was retained");
        assert!(matches!(
            Workspace::open_existing_development_reconciliation(&work),
            Err(lasso_state::Error::Busy)
        ));
        committed.verify().unwrap();
        assert!(committed.runtime.workspace.snapshot().unwrap() == before);
        drop(committed);
        let reopened = Workspace::open_existing_development_reconciliation(&work).unwrap();
        assert!(reopened.snapshot().unwrap() == before);
        drop(listener);
    }
    #[test]
    fn prepared_or_changed_writer_never_converts_into_committed_custody() {
        for changed in [false, true] {
            let root = Root::new();
            let (runtime, claim, work, _preferred) = fixture(root.path());
            let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
            if changed {
                writer.publish(|| Ok(())).unwrap();
                writer.complete(|| Ok(())).unwrap();
                let target =
                    writer.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
                        .as_str()
                        .unwrap()
                        .to_owned();
                let file = writer.parent.join(target).join("settings/port");
                fs::write(&file, fs::read(&file).unwrap()).unwrap();
            }
            let before = image(&work);
            assert!(writer.into_committed().is_err());
            assert!(image(&work) == before);
            assert!(Workspace::open_existing_development_reconciliation(&work).is_ok());
        }
    }
    fn committed_trial(root: &Path) -> (Committed, PathBuf, PathBuf, std::net::SocketAddr) {
        let (runtime, claim, work, preferred) = fixture(root);
        let expected = preferred.local_addr().unwrap();
        let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
        writer.publish(|| Ok(())).unwrap();
        writer.complete(|| Ok(())).unwrap();
        let parent = writer.parent.clone();
        let committed = writer.into_committed().unwrap();
        drop(preferred);
        (committed, work, parent, expected)
    }
    fn exchange_claim(
        owner: &mut Committed,
        expected: std::net::SocketAddr,
    ) -> ledger::exchange::Claim {
        ledger::exchange::Claim::issue(
            owner,
            format!("generated-config-exchange-operation-{}", "c".repeat(32)),
            "b".repeat(64),
            vec![expected],
            (chrono::Utc::now() + chrono::Duration::minutes(1))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        )
        .unwrap()
    }
    #[test]
    fn one_file_exchange_intent_is_durable_without_moving_any_accepted_bytes() {
        let root = Root::new();
        let (mut committed, work, parent, expected) = committed_trial(root.path());
        let original = committed
            .runtime
            .workspace
            .read("generated-config-v1")
            .unwrap()
            .unwrap();
        let target = committed.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
            .as_str()
            .unwrap()
            .to_owned();
        let before = image(&parent.join(&target));
        let claim = exchange_claim(&mut committed, expected);
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        prepared.verify().unwrap();
        let snapshot = prepared.snapshot().unwrap();
        assert_eq!(snapshot.documents["generated-config-v1"], original);
        assert_eq!(
            snapshot.documents[KEY]["generated_config_exchange_epoch"],
            1
        );
        assert_eq!(
            snapshot.documents["generated-config-exchange-v1"]["phase"],
            "prepared"
        );
        assert!(snapshot.documents["generated-config-exchange-v1"]["witness"].is_null());
        assert!(image(&parent.join(&target)) == before);
        drop(prepared);
        let mut workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        let all = image(&work);
        ledger::exchange::inspect(&workspace, &parent).unwrap();
        assert!(image(&work) == all);
        let candidate = snapshot.documents["generated-config-exchange-v1"]["candidate"]["name"]
            .as_str()
            .unwrap();
        fs::rename(parent.join(candidate), work.join("retained-candidate")).unwrap();
        let old = ledger::Inspection::open(&workspace, &parent)
            .err()
            .expect("old inspector ignored exchange epoch");
        assert!(format!("{old:#}").contains("generated_config_exchange_epoch"));
        fs::rename(work.join("retained-candidate"), parent.join(candidate)).unwrap();
        ledger::exchange::inspect(&workspace, &parent).unwrap();
        let candidate_file = parent.join(candidate).join("settings/port");
        fs::write(&candidate_file, fs::read(&candidate_file).unwrap()).unwrap();
        let drift = image(&work);
        assert!(ledger::exchange::inspect(&workspace, &parent).is_err());
        assert!(image(&work) == drift);
        assert_eq!(
            workspace.read("generated-config-v1").unwrap(),
            Some(original)
        );
        let mut altered = workspace
            .read("generated-config-exchange-v1")
            .unwrap()
            .unwrap();
        altered["capacity"] = json!("");
        workspace
            .commit(
                workspace.generation().unwrap(),
                vec![Change::put("generated-config-exchange-v1", altered)],
            )
            .unwrap();
        let bad = image(&work);
        let error = ledger::exchange::inspect(&workspace, &parent)
            .expect_err("altered rollback reservation admitted");
        assert!(format!("{error:#}").contains("exchange reservation changed"));
        assert!(image(&work) == bad);
    }
    #[test]
    fn changed_selection_and_late_exchange_denial_preserve_prior_receipt_and_root() {
        for changed in [false, true] {
            let root = Root::new();
            let (mut committed, work, parent, expected) = committed_trial(root.path());
            let claim = exchange_claim(&mut committed, expected);
            let before = committed.runtime.workspace.snapshot().unwrap();
            let target = before.documents[KEY]["data_paths"]["demo"]
                .as_str()
                .unwrap();
            let files = image(&parent.join(target));
            let foreign = if changed {
                Some(TcpListener::bind(expected).unwrap())
            } else {
                None
            };
            let mut calls = 0;
            assert!(
                ledger::exchange::Prepared::prepare(committed, claim, || {
                    calls += 1;
                    ensure!(calls == 1, "late denial");
                    Ok(())
                })
                .is_err()
            );
            assert!(image(&parent.join(target)) == files);
            let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
            assert!(workspace.snapshot().unwrap() == before);
            if changed {
                assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
            } else {
                assert_eq!(calls, 2);
            }
            drop(foreign);
        }
    }
    #[test]
    fn native_forward_exchange_preserves_original_inodes_and_commits_once() {
        let root = Root::new();
        let (mut committed, work, parent, expected) = committed_trial(root.path());
        let claim = exchange_claim(&mut committed, expected);
        let old = committed
            .runtime
            .workspace
            .read("generated-config-v1")
            .unwrap()
            .unwrap();
        let target = committed.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
            .as_str()
            .unwrap()
            .to_owned();
        let port = parent.join(&target).join("settings/port");
        let original = fs::metadata(&port).unwrap().ino();
        let untouched = image(&parent.join(&target).join("settings/root"));
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        let initial = prepared.snapshot().unwrap();
        let candidate = initial.documents["generated-config-exchange-v1"]["candidate"]["name"]
            .as_str()
            .unwrap()
            .to_owned();
        let next = fs::metadata(parent.join(&candidate).join("settings/port"))
            .unwrap()
            .ino();
        assert_ne!(next, original);
        let mut turns = Vec::new();
        prepared
            .exchange(|| Ok(()), |turn| turns.push(turn.to_owned()))
            .unwrap();
        assert_eq!(
            turns,
            ["before-exchange", "after-exchange", "witness-committed"]
        );
        assert_eq!(fs::metadata(&port).unwrap().ino(), next);
        assert_eq!(
            fs::metadata(parent.join(&candidate).join("settings/port"))
                .unwrap()
                .ino(),
            original
        );
        assert_eq!(
            fs::read_to_string(&port).unwrap(),
            expected.port().to_string()
        );
        assert!(image(&parent.join(&target).join("settings/root")) == untouched);
        let exchanged = prepared.snapshot().unwrap();
        assert_eq!(
            exchanged.documents["generated-config-exchange-v1"]["phase"],
            "exchanged"
        );
        let before = image(&work);
        assert!(prepared.exchange(|| Ok(()), |_| {}).is_err());
        assert!(image(&work) == before);
        assert!(
            prepared
                .commit(|| anyhow::bail!("late receipt denial"))
                .is_err()
        );
        assert!(prepared.snapshot().unwrap() == exchanged);
        prepared.commit(|| Ok(())).unwrap();
        let completed = prepared.snapshot().unwrap();
        assert_eq!(
            completed.documents["generated-config-exchange-v1"]["phase"],
            "committed"
        );
        assert_eq!(completed.documents["generated-config-v1"], old);
        assert_eq!(completed.documents[KEY]["data_paths"]["demo"], target);
        let before = image(&work);
        assert!(prepared.commit(|| Ok(())).is_err());
        assert!(image(&work) == before);
        drop(prepared);
        let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        let before = image(&work);
        ledger::exchange::inspect(&workspace, &parent).unwrap();
        assert!(image(&work) == before);
    }
    #[test]
    fn explicit_inverse_restores_original_inodes_without_prior_receipt_rewrite() {
        for committed_first in [false, true] {
            let root = Root::new();
            let (mut committed, work, parent, expected) = committed_trial(root.path());
            let claim = exchange_claim(&mut committed, expected);
            let mut prepared =
                ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
            let original = prepared.snapshot().unwrap();
            let target = original.documents[KEY]["data_paths"]["demo"]
                .as_str()
                .unwrap();
            let candidate = original.documents["generated-config-exchange-v1"]["candidate"]["name"]
                .as_str()
                .unwrap();
            let old_path = parent.join(target).join("settings/port");
            let new_path = parent.join(candidate).join("settings/port");
            let old_id = fs::metadata(&old_path).unwrap().ino();
            let new_id = fs::metadata(&new_path).unwrap().ino();
            let old_bytes = fs::read(&old_path).unwrap();
            let untouched = image(&parent.join(target).join("settings/root"));
            prepared.exchange(|| Ok(()), |_| {}).unwrap();
            if committed_first {
                prepared.commit(|| Ok(())).unwrap();
            }
            assert!(prepared.rollback(|| Ok(()), |_| {}).is_err());
            let before = prepared.snapshot().unwrap();
            assert!(
                prepared
                    .prepare_rollback(|| anyhow::bail!("inverse authority denied"))
                    .is_err()
            );
            assert!(prepared.snapshot().unwrap() == before);
            prepared.prepare_rollback(|| Ok(())).unwrap();
            let mut seams = Vec::new();
            prepared
                .rollback(|| Ok(()), |s| seams.push(s.to_owned()))
                .unwrap();
            assert_eq!(
                seams,
                ["before-exchange", "after-exchange", "rollback-committed"]
            );
            assert_eq!(fs::metadata(&old_path).unwrap().ino(), old_id);
            assert_eq!(fs::metadata(&new_path).unwrap().ino(), new_id);
            assert_eq!(fs::read(&old_path).unwrap(), old_bytes);
            assert!(image(&parent.join(target).join("settings/root")) == untouched);
            let snapshot = prepared.snapshot().unwrap();
            assert_eq!(
                snapshot.documents["generated-config-v1"],
                original.documents["generated-config-v1"]
            );
            assert_eq!(
                snapshot.documents["generated-config-exchange-v1"]["phase"],
                "rolled_back"
            );
            assert_eq!(
                snapshot.documents["generated-config-exchange-v1"]["accepted_generation"],
                snapshot.generation
            );
            let before = image(&work);
            assert!(prepared.prepare_rollback(|| Ok(())).is_err());
            assert!(prepared.rollback(|| Ok(()), |_| {}).is_err());
            assert!(prepared.exchange(|| Ok(()), |_| {}).is_err());
            assert!(image(&work) == before);
            drop(prepared);
            let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
            ledger::exchange::inspect(&workspace, &parent).unwrap();
            assert!(image(&work) == before);
        }
    }
    #[test]
    fn inverse_unsupported_and_late_denial_preserve_forward_inodes_and_once_only_attempt() {
        for unsupported in [false, true] {
            let root = Root::new();
            let (mut committed, work, parent, expected) = committed_trial(root.path());
            let claim = exchange_claim(&mut committed, expected);
            let mut prepared =
                ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
            prepared.exchange(|| Ok(()), |_| {}).unwrap();
            prepared.prepare_rollback(|| Ok(())).unwrap();
            let physical = image(&parent);
            let error = if unsupported {
                prepared.rollback_unsupported(|| Ok(()))
            } else {
                prepared.rollback(|| anyhow::bail!("late inverse denied"), |_| {})
            };
            assert!(error.is_err());
            assert!(image(&parent) == physical);
            assert_eq!(
                prepared.snapshot().unwrap().documents["generated-config-exchange-v1"]["phase"],
                "rollback_refused"
            );
            assert!(prepared.rollback(|| Ok(()), |_| {}).is_err());
            drop(prepared);
            let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
            ledger::exchange::inspect(&workspace, &parent).unwrap();
        }
    }
    #[test]
    fn inverse_final_callback_drift_and_persistence_loss_never_admit_retry() {
        for published_loss in [false, true] {
            let root = Root::new();
            let (mut committed, work, parent, expected) = committed_trial(root.path());
            let claim = exchange_claim(&mut committed, expected);
            let mut prepared =
                ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
            prepared.exchange(|| Ok(()), |_| {}).unwrap();
            prepared.commit(|| Ok(())).unwrap();
            prepared.prepare_rollback(|| Ok(())).unwrap();
            let snap = prepared.snapshot().unwrap();
            let target = snap.documents[KEY]["data_paths"]["demo"].as_str().unwrap();
            let candidate = snap.documents["generated-config-exchange-v1"]["candidate"]["name"]
                .as_str()
                .unwrap();
            let path = parent.join(target).join("settings/port");
            let backup = image(&parent.join(candidate).join("settings/port"));
            if published_loss {
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        prepared.rollback_observed(
                            || Ok(()),
                            |p| {
                                if p == lasso_state::CommitPhase::Published {
                                    panic!("controlled inverse native acknowledgement loss");
                                }
                            },
                        )
                    }))
                    .is_err()
                );
            } else {
                let mut calls = 0;
                assert!(
                    prepared
                        .rollback(
                            || {
                                calls += 1;
                                if calls == 2 {
                                    fs::write(&path, b"final inverse callback drift").unwrap();
                                }
                                Ok(())
                            },
                            |_| {}
                        )
                        .is_err()
                );
                assert_eq!(calls, 2);
                assert!(image(&parent.join(candidate).join("settings/port")) == backup);
            }
            let before = image(&work);
            assert!(prepared.rollback(|| Ok(()), |_| {}).is_err());
            assert!(prepared.prepare_rollback(|| Ok(())).is_err());
            assert!(image(&work) == before);
            drop(prepared);
            let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
            let before = image(&work);
            assert_eq!(
                ledger::exchange::inspect(&workspace, &parent).is_ok(),
                published_loss
            );
            assert!(image(&work) == before);
        }
    }
    #[test]
    fn inverse_final_callback_cannot_extend_original_authority_expiry() {
        let root = Root::new();
        let (mut committed, _work, parent, expected) = committed_trial(root.path());
        let expiry = chrono::Utc::now() + chrono::Duration::seconds(2);
        let claim = ledger::exchange::Claim::issue(
            &mut committed,
            format!("generated-config-exchange-operation-{}", "e".repeat(32)),
            "b".repeat(64),
            vec![expected],
            expiry.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        )
        .unwrap();
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        prepared.exchange(|| Ok(()), |_| {}).unwrap();
        prepared.prepare_rollback(|| Ok(())).unwrap();
        let physical = image(&parent);
        let mut calls = 0;
        let error = prepared
            .rollback(
                || {
                    calls += 1;
                    if calls == 2 {
                        while chrono::Utc::now() <= expiry {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                    }
                    Ok(())
                },
                |_| {},
            )
            .expect_err("expired inverse succeeded");
        assert!(format!("{error:#}").contains("expired"));
        assert_eq!(calls, 2);
        assert!(image(&parent) == physical);
        assert_eq!(
            prepared.snapshot().unwrap().documents["generated-config-exchange-v1"]["phase"],
            "rollback_refused"
        );
    }
    #[test]
    fn inverse_unwind_after_kernel_keeps_originals_but_never_infers_a_receipt() {
        let root = Root::new();
        let (mut committed, work, parent, expected) = committed_trial(root.path());
        let claim = exchange_claim(&mut committed, expected);
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        prepared.exchange(|| Ok(()), |_| {}).unwrap();
        prepared.prepare_rollback(|| Ok(())).unwrap();
        let before = prepared.snapshot().unwrap();
        let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepared.rollback(
                || Ok(()),
                |p| {
                    if p == "after-exchange" {
                        panic!("controlled inverse acknowledgement loss");
                    }
                },
            )
        }));
        assert!(stopped.is_err());
        assert!(prepared.snapshot().unwrap() == before);
        assert!(prepared.verify().is_err());
        assert!(prepared.rollback(|| Ok(()), |_| {}).is_err());
        assert!(prepared.commit(|| Ok(())).is_err());
        drop(prepared);
        let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        let before = image(&work);
        assert!(ledger::exchange::inspect(&workspace, &parent).is_err());
        assert!(image(&work) == before);
    }
    #[test]
    fn final_successful_callback_mutation_cannot_exchange_or_commit() {
        // Mutate at the final callback itself, after all earlier physical checks.
        for receipt in [false, true] {
            for replace in [false, true] {
                let root = Root::new();
                let (mut committed, work, parent, expected) = committed_trial(root.path());
                let claim = exchange_claim(&mut committed, expected);
                let mut prepared =
                    ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
                if receipt {
                    prepared.exchange(|| Ok(()), |_| {}).unwrap();
                }
                let initial = prepared.snapshot().unwrap();
                let target = initial.documents[KEY]["data_paths"]["demo"]
                    .as_str()
                    .unwrap();
                let candidate =
                    initial.documents["generated-config-exchange-v1"]["candidate"]["name"]
                        .as_str()
                        .unwrap();
                let path = parent.join(target).join("settings/port");
                let backup = parent.join(candidate).join("settings/port");
                let original = fs::metadata(&path).unwrap().ino();
                let other = image(&backup);
                let mut calls = 0;
                let mut authority = || {
                    calls += 1;
                    if calls == if receipt { 1 } else { 2 } {
                        if replace {
                            fs::rename(&path, path.with_extension("retained")).unwrap();
                        }
                        fs::write(&path, b"changed at final successful callback").unwrap();
                    }
                    Ok(())
                };
                let result = if receipt {
                    prepared.commit(&mut authority)
                } else {
                    prepared.exchange(&mut authority, |_| {})
                };
                assert!(result.is_err());
                assert_eq!(calls, if receipt { 1 } else { 2 });
                assert!(image(&backup) == other);
                if !replace {
                    assert_eq!(fs::metadata(&path).unwrap().ino(), original);
                }
                assert_eq!(
                    fs::read(&path).unwrap(),
                    b"changed at final successful callback"
                );
                if receipt {
                    assert!(prepared.snapshot().unwrap() == initial);
                } else {
                    assert_eq!(
                        prepared.snapshot().unwrap().documents["generated-config-exchange-v1"]["phase"],
                        "refused"
                    );
                    assert!(prepared.exchange(|| Ok(()), |_| {}).is_err());
                }
                let before = image(&work);
                drop(prepared);
                let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
                assert!(ledger::exchange::inspect(&workspace, &parent).is_err());
                assert!(image(&work) == before);
            }
        }
    }
    #[test]
    fn unsupported_exchange_and_late_authority_refuse_without_moving_files() {
        for unsupported in [false, true] {
            let root = Root::new();
            let (mut committed, work, parent, expected) = committed_trial(root.path());
            let claim = exchange_claim(&mut committed, expected);
            let mut prepared =
                ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
            let snap = prepared.snapshot().unwrap();
            let intent = &snap.documents["generated-config-exchange-v1"];
            let target = snap.documents[KEY]["data_paths"]["demo"].as_str().unwrap();
            let candidate = intent["candidate"]["name"].as_str().unwrap();
            let old = image(&parent.join(target));
            let new = image(&parent.join(candidate));
            let error = if unsupported {
                prepared.unsupported(|| Ok(()))
            } else {
                prepared.exchange(|| anyhow::bail!("late authority denied"), |_| {})
            }
            .expect_err("refused exchange succeeded");
            assert!(format!("{error:#}").contains(if unsupported {
                "unsupported"
            } else {
                "denied"
            }));
            assert!(image(&parent.join(target)) == old && image(&parent.join(candidate)) == new);
            assert_eq!(
                prepared.snapshot().unwrap().documents["generated-config-exchange-v1"]["phase"],
                "refused"
            );
            assert!(prepared.exchange(|| Ok(()), |_| {}).is_err());
            drop(prepared);
            let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
            ledger::exchange::inspect(&workspace, &parent).unwrap();
        }
    }
    #[test]
    fn failed_final_native_write_never_returns_committed_success_on_owner_retry() {
        let root = Root::new();
        let (mut committed, work, parent, expected) = committed_trial(root.path());
        let claim = exchange_claim(&mut committed, expected);
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        prepared.exchange(|| Ok(()), |_| {}).unwrap();
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepared.commit_observed(
                || Ok(()),
                |phase| {
                    if phase == lasso_state::CommitPhase::Published {
                        panic!("controlled native receipt acknowledgement loss");
                    }
                },
            )
        }));
        assert!(failed.is_err());
        let before = image(&work);
        assert!(prepared.commit(|| Ok(())).is_err());
        assert!(prepared.exchange(|| Ok(()), |_| {}).is_err());
        assert!(image(&work) == before);
        assert_eq!(
            prepared.snapshot().unwrap().documents["generated-config-exchange-v1"]["phase"],
            "committed"
        );
        assert!(prepared.verify().is_err());
        drop(prepared);
        let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        ledger::exchange::inspect(&workspace, &parent).unwrap();
    }
    #[test]
    fn unwind_immediately_after_kernel_exchange_cannot_mint_a_witness_or_retry() {
        let root = Root::new();
        let (mut committed, work, parent, expected) = committed_trial(root.path());
        let claim = exchange_claim(&mut committed, expected);
        let target = committed.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
            .as_str()
            .unwrap()
            .to_owned();
        let original = fs::metadata(parent.join(&target).join("settings/port"))
            .unwrap()
            .ino();
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        let initial = prepared.snapshot().unwrap();
        let candidate = initial.documents["generated-config-exchange-v1"]["candidate"]["name"]
            .as_str()
            .unwrap()
            .to_owned();
        let next = fs::metadata(parent.join(&candidate).join("settings/port"))
            .unwrap()
            .ino();
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepared.exchange(
                || Ok(()),
                |phase| {
                    if phase == "after-exchange" {
                        panic!("controlled post-exchange interruption");
                    }
                },
            )
        }));
        assert!(interrupted.is_err());
        assert_eq!(
            fs::metadata(parent.join(&target).join("settings/port"))
                .unwrap()
                .ino(),
            next
        );
        assert_eq!(
            fs::metadata(parent.join(&candidate).join("settings/port"))
                .unwrap()
                .ino(),
            original
        );
        assert!(prepared.verify().is_err());
        assert!(prepared.exchange(|| Ok(()), |_| {}).is_err());
        assert!(prepared.commit(|| Ok(())).is_err());
        assert!(prepared.snapshot().unwrap() == initial);
        drop(prepared);
        let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        let before = image(&work);
        assert!(ledger::exchange::inspect(&workspace, &parent).is_err());
        assert!(image(&work) == before);
    }
    #[test]
    fn authority_expiry_crossed_after_preparation_precedes_native_exchange() {
        let root = Root::new();
        let (mut committed, work, parent, expected) = committed_trial(root.path());
        let expiry = chrono::Utc::now() + chrono::Duration::seconds(2);
        let claim = ledger::exchange::Claim::issue(
            &mut committed,
            format!("generated-config-exchange-operation-{}", "d".repeat(32)),
            "b".repeat(64),
            vec![expected],
            expiry.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        )
        .unwrap();
        let target = committed.runtime.workspace.read(KEY).unwrap().unwrap()["data_paths"]["demo"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        let old = image(&parent.join(&target));
        let error = prepared
            .exchange(
                || Ok(()),
                |phase| {
                    if phase == "before-exchange" {
                        while chrono::Utc::now() <= expiry {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                    }
                },
            )
            .expect_err("expired exchange succeeded");
        assert!(format!("{error:#}").contains("expired"));
        assert!(image(&parent.join(&target)) == old);
        assert_eq!(
            prepared.snapshot().unwrap().documents["generated-config-exchange-v1"]["phase"],
            "refused"
        );
        drop(prepared);
        let workspace = Workspace::open_existing_development_reconciliation(&work).unwrap();
        ledger::exchange::inspect(&workspace, &parent).unwrap();
    }
    fn marked_child_root(fresh: bool) -> PathBuf {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        let root = PathBuf::from(
            std::env::var_os("SL2515_GENERATED_CHILD_ROOT").expect("explicit generated child root"),
        );
        let held = stage::absolute(&root).unwrap();
        let named = fs::symlink_metadata(&root).unwrap();
        let m = held.metadata().unwrap();
        assert!(m.is_dir() && m.mode() & 0o7777 == 0o700 && m.uid() == unsafe { geteuid() });
        assert_eq!((m.dev(), m.ino()), (named.dev(), named.ino()));
        let mut marker = fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x20800)
            .open(root.join("generated-writer-child"))
            .unwrap();
        let m = marker.metadata().unwrap();
        assert!(
            m.is_file()
                && m.nlink() == 1
                && m.uid() == unsafe { geteuid() }
                && m.mode() & 0o7777 == 0o600
        );
        let mut bytes = Vec::new();
        marker.by_ref().take(64).read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"generated-writer-child-v1\n");
        let names = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect::<BTreeSet<_>>();
        let expected = if fresh {
            vec!["generated-writer-child"]
        } else {
            vec!["generated-writer-child", "catalog", "work"]
        };
        assert_eq!(names, expected.into_iter().map(str::to_owned).collect());
        root
    }
    #[test]
    #[ignore = "explicit external generated process-kill controller only"]
    fn generated_writer_kill_child() {
        use std::io::Write;
        let root = marked_child_root(true);
        let phase = std::env::var("SL2515_GENERATED_CHILD_PHASE").unwrap();
        assert!(matches!(
            phase.as_str(),
            "prepared" | "published" | "committed"
        ));
        let (runtime, claim, _work, _preferred) = fixture(&root);
        let mut writer = Writer::prepare(runtime, claim, || Ok(())).unwrap();
        if phase != "prepared" {
            writer.publish(|| Ok(())).unwrap();
        }
        if phase == "committed" {
            writer.complete(|| Ok(())).unwrap();
        }
        println!("SL2515-WRITER-READY");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
    #[test]
    #[ignore = "explicit external generated inspection controller only"]
    fn generated_writer_inspect_child() {
        let root = marked_child_root(false);
        let workspace =
            Workspace::open_existing_development_reconciliation(root.join("work")).unwrap();
        let record = ledger::load(&workspace)
            .unwrap()
            .expect("fresh writer record");
        let value = serde_json::to_value(record).unwrap();
        assert_eq!(value["version"], 3);
        assert_eq!(value["selection"].as_array().unwrap().len(), 1);
        assert_eq!(workspace.snapshot().unwrap().minimum_reader_version(), 3);
        let parent = root.join("work/.service-lasso/native-state/services/run/demo");
        let mut inspection = ledger::Inspection::open(&workspace, &parent).unwrap();
        inspection.verify().unwrap();
        assert!(matches!(
            inspection.outcome(),
            "prepared-stage" | "published-prepared" | "committed"
        ));
        let phase = value["phase"].as_str().unwrap();
        assert!(matches!(phase, "prepared" | "committed"));
        println!("SL2515-WRITER-INSPECTED:{phase}");
    }
    #[test]
    #[ignore = "explicit generated exchange process-kill controller only"]
    fn generated_writer_exchange_kill_child() {
        use std::io::Write;
        fn ready() -> ! {
            println!("SL2515-EXCHANGE-READY");
            std::io::stdout().flush().unwrap();
            loop {
                std::thread::park();
            }
        }
        let root = marked_child_root(true);
        let phase = std::env::var("SL2515_GENERATED_CHILD_PHASE").unwrap();
        assert!(matches!(
            phase.as_str(),
            "before-exchange"
                | "after-exchange"
                | "witness-committed"
                | "receipt-committed"
                | "inverse-before"
                | "inverse-after"
                | "inverse-receipt"
        ));
        let (mut committed, _work, _parent, expected) = committed_trial(&root);
        let claim = exchange_claim(&mut committed, expected);
        let mut prepared =
            ledger::exchange::Prepared::prepare(committed, claim, || Ok(())).unwrap();
        prepared
            .exchange(
                || Ok(()),
                |point| {
                    if point == phase {
                        ready();
                    }
                },
            )
            .unwrap();
        prepared.commit(|| Ok(())).unwrap();
        if phase == "receipt-committed" {
            ready();
        }
        prepared.prepare_rollback(|| Ok(())).unwrap();
        prepared
            .rollback(
                || Ok(()),
                |point| {
                    if (phase == "inverse-before" && point == "before-exchange")
                        || (phase == "inverse-after" && point == "after-exchange")
                        || (phase == "inverse-receipt" && point == "rollback-committed")
                    {
                        ready();
                    }
                },
            )
            .unwrap();
        panic!("unreached inverse seam");
    }
    #[test]
    #[ignore = "explicit generated exchange read-only controller only"]
    fn generated_writer_exchange_inspect_child() {
        let root = marked_child_root(false);
        let workspace =
            Workspace::open_existing_development_reconciliation(root.join("work")).unwrap();
        let parent = root.join("work/.service-lasso/native-state/services/run/demo");
        ledger::exchange::inspect(&workspace, &parent).unwrap();
        let value = workspace
            .read("generated-config-exchange-v1")
            .unwrap()
            .unwrap();
        let phase = value["phase"].as_str().unwrap();
        assert!(matches!(
            phase,
            "prepared"
                | "refused"
                | "exchanged"
                | "committed"
                | "rollback_prepared"
                | "rollback_refused"
                | "rolled_back"
        ));
        println!("SL2515-EXCHANGE-INSPECTED:{phase}");
    }
}
