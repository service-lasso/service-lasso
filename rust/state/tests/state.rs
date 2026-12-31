//! SPEC-2202 R1: actual filesystem, OS lease, process death and reopen evidence.
use lasso_state::{Change, Classification, Error, WORKSPACE_POLICIES, Workspace};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
};
use tempfile::TempDir;
struct Root {
    _parent: TempDir,
    path: std::path::PathBuf,
}
impl Root {
    fn path(&self) -> &std::path::Path {
        &self.path
    }
}
fn temp() -> Root {
    let parent = TempDir::new().unwrap();
    let path = parent.path().join("workspace");
    drop(lasso_state::create_private_workspace(&path).unwrap());
    Root {
        _parent: parent,
        path,
    }
}
fn write(path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    fs::write(&path, bytes)?;
    #[cfg(windows)]
    {
        let setup=Command::new("powershell").args(["-NoProfile","-NonInteractive","-Command",
            "$ErrorActionPreference='Stop'; $sid=[System.Security.Principal.WindowsIdentity]::GetCurrent().User; $file=[System.IO.FileInfo]::new($env:LASSO_FIXTURE_FILE); $acl=$file.GetAccessControl(); $acl.SetOwner($sid); $file.SetAccessControl($acl)"])
            .env("LASSO_FIXTURE_FILE",path.as_ref()).output()?;
        if !setup.status.success() {
            return Err(std::io::Error::other(
                String::from_utf8_lossy(&setup.stderr).into_owned(),
            ));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
fn native(root: &Root, name: &str) -> std::path::PathBuf {
    root.path().join(".service-lasso/native-state").join(name)
}
fn child(root: &Root, command: &str, phase: &str) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_state-fixture"))
        .args([root.path().to_str().unwrap(), command, phase])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready.trim(), "READY");
    child
}
fn kill(child: &mut Child) {
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
}

#[test]
fn os_lease_contends_and_releases_after_abrupt_death_with_stale_metadata() {
    let root = temp();
    {
        let _ = Workspace::open(root.path()).unwrap();
    }
    write(
        native(&root, "lease"),
        r#"{"pid":1,"createdAt":"never-expire"}"#,
    )
    .unwrap();
    let mut owner = child(&root, "hold", "");
    assert!(matches!(Workspace::open(root.path()), Err(Error::Busy)));
    kill(&mut owner);
    assert_eq!(
        Workspace::open(root.path()).unwrap().generation().unwrap(),
        0
    );
}

#[test]
fn cas_reopen_and_atomic_document_set() {
    let root = temp();
    let mut state = Workspace::open(root.path()).unwrap();
    assert_eq!(
        state
            .commit(
                0,
                vec![Change::put("a", json!(1)), Change::put("b", json!([1, 2]))]
            )
            .unwrap(),
        1
    );
    assert!(matches!(
        state.commit(0, vec![Change::delete("a")]),
        Err(Error::Conflict { actual: 1, .. })
    ));
    assert_eq!(state.read("a").unwrap(), Some(json!(1)));
    drop(state);
    let mut state = Workspace::open(root.path()).unwrap();
    assert_eq!(state.snapshot().unwrap().documents.len(), 2);
    assert_eq!(state.commit(1, vec![Change::delete("a")]).unwrap(), 2);
    assert_eq!(state.read("a").unwrap(), None);
}

#[test]
fn kill_at_every_commit_phase_preserves_latest_accepted_state() {
    for (phase, generation, expected) in [
        #[cfg(any(target_os = "linux", windows))]
        ("CandidateRestaged", 1, "old"),
        ("CandidateSynced", 1, "old"),
        ("JournalSynced", 1, "old"),
        ("Published", 2, "new"),
        ("Accepted", 2, "new"),
        ("Cleaned", 2, "new"),
    ] {
        let root = temp();
        let mut state = Workspace::open(root.path()).unwrap();
        state
            .commit(0, vec![Change::put("service", json!({"value":"old"}))])
            .unwrap();
        drop(state);
        let mut writer = child(&root, "commit", phase);
        assert!(matches!(Workspace::open(root.path()), Err(Error::Busy)));
        kill(&mut writer);
        let mut reopened = Workspace::open(root.path()).unwrap();
        assert_eq!(reopened.generation().unwrap(), generation, "{phase}");
        assert_eq!(
            reopened.read("service").unwrap(),
            Some(json!({"value":expected})),
            "{phase}"
        );
        assert_eq!(
            reopened
                .commit(generation, vec![Change::put("next", json!(true))])
                .unwrap(),
            generation + 1
        );
        assert!(!native(&root, "journal.json").exists());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn guarded_commit_crash_intervals_refuse_without_mutation_until_cleaned() {
    use std::{collections::BTreeMap, path::Path};
    fn tree(root: &Path, at: &Path, out: &mut BTreeMap<std::path::PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(at).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path.strip_prefix(root).unwrap().to_path_buf();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                out.insert(rel, None);
                tree(root, &path, out);
            } else {
                assert!(kind.is_file());
                out.insert(rel, Some(fs::read(path).unwrap()));
            }
        }
    }
    fn capture(root: &Path) -> BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
        let mut result = BTreeMap::new();
        tree(root, root, &mut result);
        result
    }
    for phase in ["Published", "ReceiptStaged", "Accepted", "Cleaned"] {
        let root = temp();
        let mut ws = Workspace::open(root.path()).unwrap();
        ws.commit(0, vec![Change::put("service", json!({"value":"old"}))])
            .unwrap();
        ws.begin_worker_guards().unwrap();
        drop(ws);
        let mut writer = child(&root, "commit", phase);
        kill(&mut writer);
        let before = capture(root.path());
        let (head, accepted): (serde_json::Value, serde_json::Value) = (
            serde_json::from_slice(&fs::read(native(&root, "state.json")).unwrap()).unwrap(),
            serde_json::from_slice(&fs::read(native(&root, "accepted.json")).unwrap()).unwrap(),
        );
        assert_eq!(head["generation"], 2);
        assert_eq!(
            accepted["generation"],
            if matches!(phase, "Published" | "ReceiptStaged") {
                1
            } else {
                2
            }
        );
        assert_eq!(native(&root, "journal.json").exists(), phase != "Cleaned");
        assert_eq!(
            native(&root, "accepted.tmp").exists(),
            phase == "ReceiptStaged"
        );
        if phase == "ReceiptStaged" {
            assert_eq!(
                fs::read(native(&root, "accepted.tmp")).unwrap(),
                fs::read(native(&root, "state.json")).unwrap()
            );
        }
        if phase != "Cleaned" {
            let journal: serde_json::Value =
                serde_json::from_slice(&fs::read(native(&root, "journal.json")).unwrap()).unwrap();
            assert_eq!(journal["after"], head);
            assert!(journal["before"] == accepted || journal["after"] == accepted);
        }
        let opened = Workspace::open_runtime(root.path());
        if phase == "Cleaned" {
            let (ws, active) = opened.unwrap();
            assert!(active);
            drop(ws);
        } else {
            assert!(matches!(opened, Err(Error::Corrupt)));
        }
        assert_eq!(
            capture(root.path()),
            before,
            "guarded open changed crash evidence at {phase}"
        );
    }
}

#[test]
fn missing_corrupt_new_schema_and_duplicate_native_state_block_without_rewind() {
    for mutation in ["missing", "corrupt", "new", "duplicate", "missing-receipt"] {
        let root = temp();
        let mut state = Workspace::open(root.path()).unwrap();
        state.commit(0, vec![Change::put("a", json!(42))]).unwrap();
        drop(state);
        let before = fs::read(native(&root, "accepted.json")).unwrap();
        match mutation {
            "missing" => fs::remove_file(native(&root,"state.json")).unwrap(),
            "missing-receipt" => fs::remove_file(native(&root,"accepted.json")).unwrap(),
            "corrupt" => write(native(&root,"state.json"), b"{broken").unwrap(),
            "new" => write(native(&root,"state.json"), r#"{"schemaVersion":"service-lasso.native-state.v99","generation":1,"documents":{}}"#).unwrap(),
            _ => write(native(&root,"state.json"), r#"{"schemaVersion":"service-lasso.native-state.v1","generation":1,"generation":0,"documents":{}}"#).unwrap(),
        }
        assert!(Workspace::open(root.path()).is_err(), "{mutation}");
        if mutation != "missing-receipt" {
            assert_eq!(fs::read(native(&root, "accepted.json")).unwrap(), before);
        }
    }
}

#[test]
fn corrupt_journal_blocks_and_preserves_original_bytes() {
    let root = temp();
    {
        let _ = Workspace::open(root.path()).unwrap();
    }
    let bytes = b"{incomplete";
    write(native(&root, "journal.json"), bytes).unwrap();
    assert!(Workspace::open(root.path()).is_err());
    assert_eq!(fs::read(native(&root, "journal.json")).unwrap(), bytes);
}

#[test]
fn quotas_and_invalid_keys_fail_before_publication() {
    let root = temp();
    let mut state = Workspace::open(root.path()).unwrap();
    assert!(
        state
            .commit(0, vec![Change::put("../outside", json!(1))])
            .is_err()
    );
    assert!(
        state
            .commit(
                0,
                vec![Change::put("a", json!(1)), Change::put("a", json!(2))]
            )
            .is_err()
    );
    assert!(
        state
            .commit(0, vec![Change::put("a", json!("x".repeat(4097)))])
            .is_err()
    );
    assert_eq!(
        state.commit(0, vec![Change::put("a", json!([]))]).unwrap(),
        1
    );
    assert!(
        state
            .commit(1, vec![Change::put("large", json!(vec![0; 257]))])
            .is_err()
    );
    let mut deep = json!(true);
    for _ in 0..10 {
        deep = json!({"x":deep});
    }
    assert!(state.commit(1, vec![Change::put("deep", deep)]).is_err());
    assert_eq!(state.generation().unwrap(), 1);
}

#[test]
fn hardlinks_are_rejected_without_mutating_foreign_data() {
    let root = temp();
    let foreign = temp();
    {
        let _ = Workspace::open(root.path()).unwrap();
    }
    write(foreign.path().join("file"), b"foreign").unwrap();
    fs::hard_link(foreign.path().join("file"), native(&root, "state.json")).unwrap();
    assert!(Workspace::open(root.path()).is_err());
    assert_eq!(fs::read(foreign.path().join("file")).unwrap(), b"foreign");
}

#[test]
fn actual_legacy_envelopes_classify_and_preserve_custom_root() {
    let root = temp();
    let workspace = Workspace::open(root.path()).unwrap();
    assert_eq!(
        workspace.inspect(&WORKSPACE_POLICIES[0]).classification,
        Classification::Missing
    );
    let path = root.path().join(".service-lasso/processes.json");
    let bytes = br#"{"version":1,"entries":[],"updatedAt":"2026-12-23T00:00:00Z"}"#;
    write(&path, bytes).unwrap();
    assert_eq!(
        workspace.inspect(&WORKSPACE_POLICIES[0]).classification,
        Classification::Legacy
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    write(&path, br#"{"version":99,"entries":[]}"#).unwrap();
    assert_eq!(
        workspace.inspect(&WORKSPACE_POLICIES[0]).classification,
        Classification::UnsupportedNew
    );
    write(&path, br#"{"version":1,"entries":[],"entries":[]}"#).unwrap();
    assert_eq!(
        workspace.inspect(&WORKSPACE_POLICIES[0]).classification,
        Classification::Corrupt
    );
    write(&path, vec![b' '; lasso_state::MAX_BYTES + 1]).unwrap();
    assert_eq!(
        workspace.inspect(&WORKSPACE_POLICIES[0]).classification,
        Classification::Oversized
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlink_ancestors_leaf_fifo_and_untrusted_modes() {
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    };
    let root = temp();
    let foreign = temp();
    symlink(foreign.path(), root.path().join("linked")).unwrap();
    assert!(Workspace::open(root.path().join("linked")).is_err());
    {
        let _ = Workspace::open(root.path()).unwrap();
    }
    symlink(foreign.path().join("file"), native(&root, "state.json")).unwrap();
    assert!(Workspace::open(root.path()).is_err());
    fs::remove_file(native(&root, "state.json")).unwrap();
    let name = std::ffi::CString::new(native(&root, "state.json").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(Workspace::open(root.path()).is_err());
    fs::remove_file(native(&root, "state.json")).unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o777)).unwrap();
    assert!(matches!(Workspace::open(root.path()), Err(Error::Owner)));
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(windows)]
#[test]
fn rejects_native_windows_junction_ancestor() {
    let root = temp();
    let foreign = temp();
    let link = root.path().join("junction");
    assert!(
        Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(foreign.path())
            .status()
            .unwrap()
            .success()
    );
    assert!(Workspace::open(&link).is_err());
    fs::remove_dir(link).unwrap();
}

#[test]
fn manifest_decoder_rejects_duplicates_and_separates_manifest_state_quotas() {
    use lasso_state::decode_bounded_json;
    assert!(decode_bounded_json(br#"{"nested":{"a":1,"a":2}}"#).is_err());
    let large = serde_json::to_vec(&json!({"inline": "x".repeat(100_000)})).unwrap();
    assert!(decode_bounded_json(&large).is_ok());
    assert!(decode_bounded_json(&vec![b' '; lasso_state::MAX_BYTES + 1]).is_err());
    let mut deep = json!(true);
    for _ in 0..32 {
        deep = json!([deep]);
    }
    assert!(decode_bounded_json(&serde_json::to_vec(&deep).unwrap()).is_ok());
    deep = json!([deep]);
    assert!(decode_bounded_json(&serde_json::to_vec(&deep).unwrap()).is_err());
    let root = temp();
    let mut state = Workspace::open(root.path()).unwrap();
    assert!(
        state
            .commit(
                0,
                vec![Change::put(
                    "manifest",
                    serde_json::from_slice(&large).unwrap()
                )]
            )
            .is_err()
    );
    assert_eq!(state.generation().unwrap(), 0);
}

#[test]
fn private_creation_is_exclusive_and_never_adopts_existing_roots() {
    let parent = TempDir::new().unwrap();
    let path = parent.path().join("owned");
    drop(lasso_state::create_private_workspace(&path).unwrap());
    let before = fs::read(path.join(".service-lasso/native-state/lease")).unwrap();
    assert!(lasso_state::create_private_workspace(&path).is_err());
    assert_eq!(
        fs::read(path.join(".service-lasso/native-state/lease")).unwrap(),
        before
    );
    assert!(lasso_state::create_private_workspace(std::path::Path::new("relative")).is_err());
}

#[cfg(windows)]
#[test]
fn rejects_windows_broad_writer_acl_even_with_current_user_owner() {
    let root = temp();
    let setup=Command::new("powershell").args(["-NoProfile","-NonInteractive","-Command",
        "$ErrorActionPreference='Stop'; $dir=[System.IO.DirectoryInfo]::new($env:LASSO_FIXTURE_ROOT); $acl=$dir.GetAccessControl(); $everyone=[System.Security.Principal.SecurityIdentifier]::new('S-1-1-0'); $rule=[System.Security.AccessControl.FileSystemAccessRule]::new($everyone,'FullControl','Allow'); $acl.AddAccessRule($rule); $dir.SetAccessControl($acl)"])
        .env("LASSO_FIXTURE_ROOT",root.path()).output().unwrap();
    assert!(
        setup.status.success(),
        "{}",
        String::from_utf8_lossy(&setup.stderr)
    );
    assert!(matches!(Workspace::open(root.path()), Err(Error::Owner)));
}

#[test]
fn accepted_bytes_are_validated_per_call_even_near_capacity() {
    let root = temp();
    let mut ws = Workspace::open(root.path()).unwrap();
    let payload = json!(vec!["x".repeat(3950); 64]);
    ws.commit(0, vec![Change::put("existing", payload.clone())])
        .unwrap();
    let path = native(&root, "state.json");
    let receipt = native(&root, "accepted.json");
    let original = fs::read(&path).unwrap();
    assert_eq!(ws.read("existing").unwrap(), Some(payload.clone()));
    let mut equivalent = original.clone();
    equivalent.push(b' ');
    write(&receipt, &equivalent).unwrap();
    assert_eq!(ws.read("existing").unwrap(), Some(payload));
    let mut mismatch = original.clone();
    let offset = mismatch.windows(16).position(|w| w == [b'x'; 16]).unwrap();
    mismatch[offset] = b'y';
    write(&receipt, &mismatch).unwrap();
    assert!(ws.snapshot().is_err());
    assert!(
        ws.commit(1, vec![Change::put("another", json!(1))])
            .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    write(&receipt, &original).unwrap();
    assert_eq!(ws.generation().unwrap(), 1);
    for bad in [b"{".as_slice(), br#"{"generation":1,"generation":1}"#] {
        write(&path, bad).unwrap();
        write(&receipt, bad).unwrap();
        assert!(ws.snapshot().is_err());
        assert_eq!(fs::read(&path).unwrap(), bad);
    }
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn journal_publication_does_not_replace_unexpected_entry() {
    use lasso_state::CommitPhase;
    let root = temp();
    let mut state = Workspace::open(root.path()).unwrap();
    state.commit(0, vec![Change::put("a", json!(1))]).unwrap();
    let journal = native(&root, "journal.json");
    let result = state.commit_observed(1, vec![Change::put("a", json!(2))], |phase| {
        if phase == CommitPhase::CandidateSynced {
            write(&journal, b"foreign").unwrap();
        }
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&journal).unwrap(), b"foreign");
    drop(state);
    assert!(Workspace::open(root.path()).is_err());
    assert_eq!(fs::read(&journal).unwrap(), b"foreign");
}

#[test]
fn interrupted_commit_preserves_committed_receipt_segments() {
    for phase in [
        "CandidateSynced",
        "JournalSynced",
        #[cfg(any(target_os = "linux", windows))]
        "CandidateRestaged",
        "Published",
        "Accepted",
        "Cleaned",
    ] {
        let root = temp();
        let mut state = Workspace::open(root.path()).unwrap();
        let receipt = b"retained operation receipt";
        let id = state.stage_receipts(receipt).unwrap();
        state
            .commit(0, vec![Change::put("retired-segments", json!([id]))])
            .unwrap();
        drop(state);
        let mut writer = child(&root, "commit", phase);
        kill(&mut writer);
        let reopened = Workspace::open(root.path()).unwrap();
        assert_eq!(
            reopened.read("retired-segments").unwrap(),
            Some(json!([id]))
        );
        assert_eq!(reopened.read_receipts(&id).unwrap(), receipt);
    }
}

#[cfg(windows)]
#[test]
fn partial_journal_staging_is_non_authoritative_after_actual_process_death() {
    let root = temp();
    let mut state = Workspace::open(root.path()).unwrap();
    state
        .commit(0, vec![Change::put("service", json!({"value":"old"}))])
        .unwrap();
    drop(state);
    let mut writer = child(&root, "commit", "CandidatePartial");
    assert!(matches!(Workspace::open(root.path()), Err(Error::Busy)));
    let partial = fs::read(native(&root, "candidate.json")).unwrap();
    assert!(!partial.is_empty());
    assert!(
        std::fs::OpenOptions::new()
            .write(true)
            .open(native(&root, "candidate.json"))
            .is_err()
    );
    assert_eq!(fs::read(native(&root, "candidate.json")).unwrap(), partial);
    assert!(serde_json::from_slice::<serde_json::Value>(&partial).is_err());
    assert!(!native(&root, "journal.json").exists());
    kill(&mut writer);
    let reopened = Workspace::open(root.path()).unwrap();
    assert_eq!(reopened.generation().unwrap(), 1);
    assert_eq!(
        reopened.read("service").unwrap(),
        Some(json!({"value":"old"}))
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires pinned prior native state-fixture in LASSO_PRIOR_STATE_FIXTURE"]
fn pinned_prior_reader_recovers_actual_killed_windows_writer() {
    use sha2::{Digest, Sha256};
    let prior = std::env::var_os("LASSO_PRIOR_STATE_FIXTURE").expect("prior reader path");
    let expected_hash =
        std::env::var("LASSO_PRIOR_STATE_FIXTURE_SHA256").expect("prior reader digest");
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read(&prior).unwrap())),
        expected_hash
    );
    for phase in [
        "CandidatePartial",
        "CandidateSynced",
        "JournalSynced",
        "CandidateRestaged",
        "Published",
        "Accepted",
        "Cleaned",
    ] {
        let root = temp();
        let mut state = Workspace::open(root.path()).unwrap();
        state
            .commit(0, vec![Change::put("service", json!({"value":"old"}))])
            .unwrap();
        let receipt = b"retained operation receipt";
        let id = state.stage_receipts(receipt).unwrap();
        state
            .commit(1, vec![Change::put("retired-segments", json!([id]))])
            .unwrap();
        drop(state);
        let mut writer = child(&root, "commit", phase);
        assert!(matches!(Workspace::open(root.path()), Err(Error::Busy)));
        kill(&mut writer);
        let result = Command::new(&prior)
            .arg(root.path())
            .arg("inspect")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "prior reader failed at {phase}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let reopened = Workspace::open(root.path()).unwrap();
        let published = matches!(phase, "Published" | "Accepted" | "Cleaned");
        assert_eq!(
            reopened.generation().unwrap(),
            if published { 3 } else { 2 },
            "{phase}"
        );
        assert_eq!(
            reopened.read("service").unwrap(),
            Some(json!({"value":if published {"new"} else {"old"}}))
        );
        assert_eq!(reopened.read_receipts(&id).unwrap(), receipt);
    }
    for phase in [
        "CandidatePartial",
        "CandidateSynced",
        "JournalSynced",
        "CandidateRestaged",
        "Published",
        "Accepted",
        "Cleaned",
    ] {
        let root = temp();
        let mut state = Workspace::open(root.path()).unwrap();
        state
            .commit(0, vec![Change::put("service", json!({"value":"old"}))])
            .unwrap();
        drop(state);
        let mut writer = child(&root, "commit-fenced", phase);
        assert!(matches!(Workspace::open(root.path()), Err(Error::Busy)));
        kill(&mut writer);
        let names = [
            "state.json",
            "accepted.json",
            "candidate.json",
            "journal.json",
            "accepted.tmp",
        ];
        let image = || {
            names
                .iter()
                .map(|name| fs::read(native(&root, name)).ok())
                .collect::<Vec<_>>()
        };
        let before = image();
        let result = Command::new(&prior)
            .arg(root.path())
            .arg("inspect")
            .output()
            .unwrap();
        if matches!(phase, "CandidatePartial" | "CandidateSynced") {
            assert!(
                result.status.success(),
                "prior reader refused unpublished candidate at {phase}"
            );
        } else {
            assert!(
                !result.status.success(),
                "prior reader accepted reader-fenced {phase}"
            );
            assert_eq!(
                image(),
                before,
                "prior reader changed fenced state at {phase}"
            );
        }
        let reopened = Workspace::open(root.path()).unwrap();
        let published = matches!(phase, "Published" | "Accepted" | "Cleaned");
        assert_eq!(
            reopened.snapshot().unwrap().minimum_reader_version(),
            if published { 2 } else { 1 }
        );
    }
    let root = temp();
    drop(Workspace::open(root.path()).unwrap());
    let journal = native(&root, "journal.json");
    write(&journal, b"{incomplete").unwrap();
    let result = Command::new(&prior)
        .arg(root.path())
        .arg("inspect")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(fs::read(journal).unwrap(), b"{incomplete");
}
