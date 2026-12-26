//! Generated process-kill fixture only; never a product trust/installer entrypoint.
#[path = "bundle_stage_fixture/execution.rs"]
mod execution;
use anyhow::{Result, ensure};
use lasso_updater::{Envelope, Trust, bundle};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};
fn state_bytes(root: &Path) -> Result<BTreeMap<std::path::PathBuf, Vec<u8>>> {
    fn visit(path: &Path, rows: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) -> Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let meta = entry.path().symlink_metadata()?;
            ensure!(!meta.file_type().is_symlink(), "fixture state alias");
            if meta.is_dir() {
                visit(&entry.path(), rows)?;
            } else if meta.is_file() {
                rows.insert(entry.path(), fs::read(entry.path())?);
            } else {
                anyhow::bail!("fixture special state member");
            }
        }
        Ok(())
    }
    let mut rows = BTreeMap::new();
    visit(&root.join(".service-lasso"), &mut rows)?;
    Ok(rows)
}
fn fixture_signer(root: &Path) -> Result<Ed25519KeyPair> {
    let path = root.join(".qualification-signer.pkcs8");
    let raw = if path.try_exists()? {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && !meta.file_type().is_symlink() && meta.len() <= 4096,
            "invalid fixture signer"
        );
        fs::read(path)?
    } else {
        let raw = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("fixture entropy unavailable"))?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        file.write_all(raw.as_ref())?;
        file.sync_all()?;
        raw.as_ref().to_vec()
    };
    Ed25519KeyPair::from_pkcs8(&raw).map_err(|_| anyhow::anyhow!("fixture signer refused"))
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    ensure!(
        args.len() == 6,
        "release, archive, source, version, existing root, mode required"
    );
    let root = Path::new(&args[4]);
    ensure!(
        root.is_absolute() && root.symlink_metadata()?.is_dir(),
        "controlled fixture root required"
    );
    let data = fs::read(&args[0])?;
    ensure!(data.len() <= 16384, "bounded fixture release required");
    let release: bundle::Release =
        serde_json::from_value(lasso_state::decode_bounded_json(&data)?)?;
    ensure!(
        release.source_commit == args[2] && release.version == args[3],
        "fixture identity mismatch"
    );
    let signer = fixture_signer(root)?;
    let trust = Trust {
        keys: BTreeMap::from([(
            "generated-qualification-only".into(),
            signer.public_key().as_ref().try_into()?,
        )]),
        revoked: BTreeSet::new(),
        channel: release.channel.clone(),
    };
    let enrollment = bundle::Enrollment {
        schema_version: 1,
        product: "service-lasso-core-bundle".into(),
        bundle_enabled: true,
        policy: lasso_updater::Policy::default(),
    };
    let mut store = bundle::Store::open_pre_enrolled(root, trust.clone(), enrollment.clone())?;
    if args[5] == "manage-detached" {
        use std::io::{BufRead, Read};
        let input = std::io::stdin();
        let mut input = input.lock();
        let mut frame = Vec::new();
        input.by_ref().take(16385).read_until(b'\n', &mut frame)?;
        ensure!(
            frame.len() <= 16384 && frame.ends_with(b"\n"),
            "bounded private management frame required"
        );
        let frame = lasso_state::decode_bounded_json(&frame)?;
        let binding: lasso_state::NativeInstance =
            serde_json::from_value(frame["binding"].clone())?;
        let workspace = Path::new(
            frame["workspace"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("workspace absent"))?,
        );
        let catalog = Path::new(
            frame["catalog"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("catalog absent"))?,
        );
        ensure!(
            workspace == root.join("generated-runtime-workspace")
                && catalog == root.join("generated-runtime-catalog"),
            "foreign generated management lane"
        );
        let tag = binding
            .artifact_tag
            .clone()
            .ok_or_else(|| anyhow::anyhow!("artifact tag absent"))?;
        let token = frame["admin"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("private credential absent"))?
            .to_owned();
        let mut channel = lasso_native::native_socket::Verified::connect(
            workspace, catalog, binding, token, "admin",
        )
        .map_err(|_| anyhow::anyhow!("fresh management connection refused"))?;
        let before = state_bytes(root)?;
        let (mut prepared, captured) = store.reopen_runtime(&mut channel, &tag)?;
        ensure!(
            store.retire_runtime(&mut prepared, &captured).is_err(),
            "live detached runtime retired"
        );
        ensure!(
            state_bytes(root)? == before,
            "detached live management mutated state"
        );
        println!(
            "{}",
            serde_json::json!({"phase":"LiveReopened","productionAdmission":false})
        );
        std::io::stdout().flush()?;
        let mut proceed = Vec::new();
        input.by_ref().take(17).read_until(b'\n', &mut proceed)?;
        ensure!(
            proceed == b"stopped\n",
            "confirmed child exit signal required"
        );
        ensure!(
            captured.bound_stopped().unwrap_or(false),
            "detached runtime not bound stopped"
        );
        let retired = store.retire_runtime(&mut prepared, &captured)?;
        println!(
            "{}",
            serde_json::json!({"classification":"generated-installer-process-exit-management","retired":retired,"productionAdmission":false,"selectionAuthorized":false})
        );
        return Ok(());
    }
    if matches!(args[5].as_str(), "inspect-runtime" | "remove-runtime") {
        drop(store);
        let mut workspace = lasso_state::Workspace::open(root)?;
        let value = workspace.read("core-bundle-runtime-custody-v1")?;
        if args[5] == "remove-runtime" {
            workspace.commit(
                workspace.generation()?,
                vec![lasso_state::Change::delete(
                    "core-bundle-runtime-custody-v1",
                )],
            )?;
        }
        println!("{}", serde_json::json!({"runtimeCustody":value}));
        return Ok(());
    }
    if matches!(
        args[5].as_str(),
        "status" | "rollback" | "execute-selected" | "remove-selection" | "select-retained"
    ) {
        if args[5] == "remove-selection" {
            drop(store);
            let mut state = lasso_state::Workspace::open(root)?;
            let revision = state.generation()?;
            state.commit(
                revision,
                vec![lasso_state::Change::delete("core-bundle-selection-v1")],
            )?;
            println!(
                "{}",
                serde_json::json!({"removed":true,"selectionAuthorized":false})
            );
            return Ok(());
        }
        let selected = if args[5] == "rollback" {
            store.rollback(true)?
        } else if args[5] == "select-retained" {
            store.select(&release.sha256, true)?
        } else {
            store.selected()?
        };
        if args[5] == "execute-selected" {
            let mut prepared = store.materialize_selected()?;
            store.record_runtime_intent(&mut prepared)?;
            execution::run(&mut prepared, root, |prepared, captured| {
                store.record_runtime_capture(prepared, captured)
            })?;
        }
        println!(
            "{}",
            serde_json::json!({"classification":"generated-selection-metadata-only","selected":selected,"highestSequence":store.highest_sequence()?,"productionAdmission":false,"selectionAuthorized":false})
        );
        return Ok(());
    }
    if matches!(args[5].as_str(), "corrupt-owned" | "conflict-owned") {
        drop(store);
        let mut state = lasso_state::Workspace::open(root)?;
        let revision = state.generation()?;
        let value = if args[5] == "corrupt-owned" {
            serde_json::json!({"unknown":true})
        } else {
            let incoming = state
                .read("core-bundle-incoming-v1")?
                .ok_or_else(|| anyhow::anyhow!("fixture incoming missing"))?;
            serde_json::json!({(release.sha256.clone()):{"envelope":incoming["envelope"],"identity":incoming["identity"]}})
        };
        state.commit(
            revision,
            vec![lasso_state::Change::put("core-bundle-owned-v1", value)],
        )?;
        println!(
            "{}",
            serde_json::json!({"classification":"generated-corruption-only","productionAdmission":false})
        );
        return Ok(());
    }
    let payload = serde_json::to_string(&release)?;
    let envelope = Envelope {
        key: "generated-qualification-only".into(),
        signature: signer.sign(payload.as_bytes()).as_ref().to_vec(),
        payload,
    };
    if args[5] == "recover" {
        store.recover_staging()?;
        if store.retained_archive(&release.sha256).is_err() {
            store.stage_archive(&envelope, fs::File::open(&args[1])?)?;
        }
    } else {
        ensure!(
            args[5] == "stage"
                || args[5].starts_with("checkpoint:")
                || args[5].starts_with("prepare")
                || args[5].starts_with("select"),
            "invalid fixture mode"
        );
        store.stage_archive_observed(&envelope, fs::File::open(&args[1])?, |phase| {
            if args[5] == format!("checkpoint:{phase:?}") {
                println!("{}", serde_json::json!({"phase":format!("{phase:?}")}));
                std::io::stdout().flush().unwrap();
                let mut input = String::new();
                let _ = std::io::stdin().read_line(&mut input);
                std::process::exit(91);
            }
        })?;
    }
    let (retained, contents) = store.retained_archive(&release.sha256)?;
    ensure!(
        retained.release().source_commit == args[2]
            && retained.release().version == args[3]
            && contents.files().len() == 6,
        "retained fixture identity changed"
    );
    if args[5].starts_with("select") {
        let selected = store.select_observed(&release.sha256, true, |phase| {
            if args[5] == format!("select:{phase:?}")
                || args[5] == "select-expire" && phase == bundle::SelectionPhase::TrialFinished
            {
                println!("{}", serde_json::json!({"phase":format!("{phase:?}")}));
                std::io::stdout().flush().unwrap();
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                if args[5] != "select-expire" {
                    std::process::exit(91);
                }
            }
        })?;
        println!(
            "{}",
            serde_json::json!({"classification":"generated-selection-metadata-only","selected":selected,"highestSequence":store.highest_sequence()?,"productionAdmission":false,"selectionAuthorized":false})
        );
        return Ok(());
    }
    if args[5].starts_with("prepare") {
        let mut prepared = store.materialize_retained_observed(&release.sha256, |phase| {
            if args[5] == format!("prepare:{phase:?}") {
                println!("{}", serde_json::json!({"phase":format!("{phase:?}")}));
                std::io::stdout().flush().unwrap();
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                std::process::exit(91);
            }
        })?;
        prepared.check()?;
        if matches!(
            args[5].as_str(),
            "prepare-management-detach"
                | "prepare-management-detach-uncertain"
                | "prepare-management-detach-kill"
                | "prepare-management-detach-uncertain-kill"
        ) {
            store.record_runtime_intent(&mut prepared)?;
            execution::run_detached(
                &mut prepared,
                root,
                args[5].ends_with("-kill"),
                |prepared, captured| {
                    if args[5].starts_with("prepare-management-detach-uncertain") {
                        Ok(())
                    } else {
                        store.record_runtime_capture(prepared, captured)
                    }
                },
            )?;
            anyhow::bail!("detached fixture unexpectedly returned");
        }
        if args[5] == "prepare-management" {
            store.record_runtime_intent(&mut prepared)?;
            let mut owner = Some(store);
            let (mut reopened, captured) =
                execution::run_owned(prepared, root, |mut prepared, channel, captured| {
                    owner
                        .as_mut()
                        .unwrap()
                        .record_runtime_capture(&mut prepared, captured)?;
                    let tag = prepared.profile().tag()?;
                    let directory = prepared.directory().to_path_buf();
                    drop(prepared);
                    drop(owner.take());
                    let mut next =
                        bundle::Store::open_pre_enrolled(root, trust.clone(), enrollment.clone())?;
                    let before = state_bytes(root)?;
                    ensure!(
                        next.reopen_runtime(channel, &"0".repeat(64)).is_err(),
                        "unknown runtime reopened"
                    );
                    ensure!(
                        next.reopen_runtime(channel, "invalid").is_err(),
                        "malformed runtime tag accepted"
                    );
                    let unknown = directory.join("unknown");
                    fs::write(&unknown, b"retained test member")?;
                    ensure!(
                        next.reopen_runtime(channel, &tag).is_err(),
                        "unknown payload accepted"
                    );
                    fs::remove_file(unknown)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let metadata = directory.join("core-provenance.json");
                        let original = fs::read(&metadata)?;
                        fs::set_permissions(&metadata, fs::Permissions::from_mode(0o600))?;
                        ensure!(
                            next.reopen_runtime(channel, &tag).is_err(),
                            "metadata mode drift accepted"
                        );
                        let mut changed = original.clone();
                        changed[0] ^= 1;
                        fs::write(&metadata, &changed)?;
                        fs::set_permissions(&metadata, fs::Permissions::from_mode(0o400))?;
                        ensure!(
                            next.reopen_runtime(channel, &tag).is_err(),
                            "metadata byte drift accepted"
                        );
                        fs::set_permissions(&metadata, fs::Permissions::from_mode(0o600))?;
                        fs::write(&metadata, &original)?;
                        fs::set_permissions(&metadata, fs::Permissions::from_mode(0o400))?;
                        let held_original = root.join(".management-original");
                        fs::rename(&metadata, &held_original)?;
                        fs::write(&metadata, &original)?;
                        fs::set_permissions(&metadata, fs::Permissions::from_mode(0o400))?;
                        ensure!(
                            next.reopen_runtime(channel, &tag).is_err(),
                            "same-byte replacement accepted"
                        );
                        fs::remove_file(&metadata)?;
                        fs::rename(held_original, metadata)?;
                    }
                    let (mut reopened, fresh) = next.reopen_runtime(channel, &tag)?;
                    ensure!(
                        fresh.binding() == captured.binding(),
                        "fresh management binding changed"
                    );
                    ensure!(
                        next.retire_runtime(&mut reopened, &fresh).is_err(),
                        "live runtime retired"
                    );
                    ensure!(
                        next.reopen_runtime(channel, &"0".repeat(64)).is_err(),
                        "unknown runtime reopened"
                    );
                    channel
                        .shutdown()
                        .map_err(|_| anyhow::anyhow!("controlled management shutdown refused"))?;
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
                    while !fresh.bound_stopped().unwrap_or(false) {
                        ensure!(
                            std::time::Instant::now() < deadline,
                            "controlled management stop deadline"
                        );
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    ensure!(
                        next.reopen_runtime(channel, &tag).is_err(),
                        "stopped/unavailable runtime reopened as live"
                    );
                    ensure!(
                        state_bytes(root)? == before,
                        "management/refusal changed durable state"
                    );
                    owner = Some(next);
                    Ok(reopened)
                })?;
            let retired = owner
                .as_mut()
                .unwrap()
                .retire_runtime(&mut reopened, &captured)?;
            println!(
                "{}",
                serde_json::json!({"classification":"generated-live-management-handle-release-only", "retired":retired,"productionAdmission":false,"selectionAuthorized":false})
            );
            return Ok(());
        }
        if args[5] == "prepare-runtime-intent" {
            store.record_runtime_intent(&mut prepared)?;
            println!("{}", serde_json::json!({"phase":"RuntimeIntent"}));
            std::io::stdout().flush()?;
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            return Ok(());
        }
        let mut retirement = None;
        let mut retirement_refused = false;
        let executed = if args[5].starts_with("prepare-execute") {
            store.record_runtime_intent(&mut prepared)?;
            ensure!(
                store.record_runtime_intent(&mut prepared).is_err(),
                "duplicate runtime intent accepted"
            );
            let captured = execution::run(&mut prepared, root, |prepared, captured| {
                store.record_runtime_capture(prepared, captured)?;
                ensure!(
                    store.record_runtime_capture(prepared, captured).is_err(),
                    "duplicate runtime capture accepted"
                );
                Ok(())
            })?;
            if args[5].starts_with("prepare-execute-retire") {
                let collision = if args[5] == "prepare-execute-retire-collision" {
                    Some(lasso_state::ArtifactGuard::acquire(
                        prepared.profile().clone(),
                    )?)
                } else {
                    None
                };
                if args[5] == "prepare-execute-retire-unknown" {
                    fs::write(
                        prepared.directory().join("unknown"),
                        b"retained foreign bytes",
                    )?;
                }
                if args[5] == "prepare-execute-retire-tamper" {
                    let path = prepared
                        .directory()
                        .join(format!("lasso-api{}", std::env::consts::EXE_SUFFIX));
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
                    }
                    let mut bytes = fs::read(&path)?;
                    let last = bytes.len() - 1;
                    bytes[last] ^= 1;
                    fs::write(&path, bytes)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o500))?;
                    }
                }
                let retirement_directory = prepared.directory().to_path_buf();
                let result = store.retire_runtime_observed(&mut prepared, &captured, |phase| {
                    if args[5] == "prepare-execute-retire-late"
                        && phase == bundle::RetirePhase::PayloadRemoved
                    {
                        fs::write(
                            retirement_directory.join("late-unknown"),
                            b"retained late member",
                        )
                        .unwrap();
                    }
                    if args[5] == format!("prepare-execute-retire:{phase:?}") {
                        println!("{}", serde_json::json!({"phase":format!("{phase:?}")}));
                        std::io::stdout().flush().unwrap();
                        let mut line = String::new();
                        let _ = std::io::stdin().read_line(&mut line);
                        std::process::exit(91);
                    }
                });
                if collision.is_some()
                    || args[5].ends_with("-unknown")
                    || args[5].ends_with("-tamper")
                    || args[5].ends_with("-late")
                {
                    ensure!(result.is_err(), "unsafe retirement accepted");
                    retirement_refused = true;
                } else {
                    retirement = Some(result?);
                    ensure!(prepared.check().is_err(), "retired materialization reused");
                    ensure!(
                        lasso_state::ArtifactGuard::acquire(prepared.profile().clone()).is_err(),
                        "late artifact holder admitted"
                    );
                }
                drop(collision);
            }
            true
        } else {
            false
        };
        let mut permission_cases = 0;
        #[cfg(unix)]
        if args[5] == "prepare-live-modes" {
            use std::os::unix::fs::PermissionsExt;
            for (name, identity) in &release.files {
                let path = prepared.directory().join(name);
                let expected = if identity.executable { 0o500 } else { 0o400 };
                for changed in [
                    if identity.executable { 0o400 } else { 0o500 },
                    expected | 0o4000,
                ] {
                    fs::set_permissions(&path, fs::Permissions::from_mode(changed))?;
                    ensure!(prepared.check().is_err(), "live permission drift admitted");
                    fs::set_permissions(&path, fs::Permissions::from_mode(expected))?;
                    prepared.check()?;
                    permission_cases += 1;
                }
            }
        }
        println!(
            "{}",
            serde_json::json!({"classification":"generated-materialization-only","directory":prepared.directory(),"profile":prepared.profile(),"selectionAuthorized":false,"permissionDriftRefusals":permission_cases,"generatedCanonicalExecution":executed,"runtimeAccountingNegativeRefusals":if executed {2} else {0},"retirement":retirement,"retirementRefused":retirement_refused})
        );
        return Ok(());
    }
    println!(
        "{}",
        serde_json::json!({"classification":"generated-bundle-archive-custody","sourceRevision":release.source_commit,"version":release.version,"files":contents.files().len(),"highestSequence":store.highest_sequence()?,"productionAdmission":false,"runtimeEffectsVerified":false})
    );
    Ok(())
}
