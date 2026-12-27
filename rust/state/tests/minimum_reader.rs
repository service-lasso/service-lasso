use lasso_state::{Change, CommitPhase, Error, Snapshot, Workspace, create_private_workspace};
use serde_json::{Value, json};
use std::{fs, path::Path};
fn image(root: &Path) -> Vec<Option<Vec<u8>>> {
    [
        "state.json",
        "accepted.json",
        "candidate.json",
        "journal.json",
        "accepted.tmp",
    ]
    .iter()
    .map(|n| fs::read(root.join(".service-lasso/native-state").join(n)).ok())
    .collect()
}
#[test]
fn v1_bytes_remain_default_and_fenced_unrelated_commits_cannot_downgrade() {
    assert_eq!(
        serde_json::to_string(&Snapshot::default()).unwrap(),
        r#"{"schemaVersion":"service-lasso.native-state.v1","generation":0,"documents":{}}"#
    );
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let mut ws = create_private_workspace(&root).unwrap();
    ws.commit(0, vec![Change::put("ordinary", json!(1))])
        .unwrap();
    assert_eq!(ws.snapshot().unwrap().minimum_reader_version(), 1);
    assert!(
        serde_json::to_value(ws.snapshot().unwrap())
            .unwrap()
            .get("minimumReaderVersion")
            .is_none()
    );
    ws.commit_observed_with_minimum_reader(1, vec![Change::put("fenced", json!(true))], 2, |_| {})
        .unwrap();
    ws.commit(2, vec![Change::put("unrelated", json!("later"))])
        .unwrap();
    assert_eq!(ws.snapshot().unwrap().minimum_reader_version(), 2);
    for minimum in [0, 1, 4, u32::MAX] {
        let before = image(&root);
        assert!(matches!(
            ws.commit_observed_with_minimum_reader(3, vec![], minimum, |_| {}),
            Err(Error::Unsupported)
        ));
        assert!(image(&root) == before);
    }
    drop(ws);
    assert_eq!(
        Workspace::open(&root)
            .unwrap()
            .snapshot()
            .unwrap()
            .minimum_reader_version(),
        2
    );
}
#[test]
fn cross_reader_publication_phases_follow_actual_commit_point() {
    for phase in [
        CommitPhase::CandidateSynced,
        CommitPhase::JournalSynced,
        CommitPhase::Published,
        CommitPhase::Accepted,
        CommitPhase::Cleaned,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        let mut ws = create_private_workspace(&root).unwrap();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ws
                .commit_observed_with_minimum_reader(
                    0,
                    vec![Change::put("fenced", json!(true))],
                    2,
                    |seen| assert_ne!(seen, phase, "controlled persistence seam")
                )))
            .is_err()
        );
        drop(ws);
        let mut ws = Workspace::open(&root).unwrap();
        let adopted = matches!(
            phase,
            CommitPhase::Published | CommitPhase::Accepted | CommitPhase::Cleaned
        );
        assert_eq!(
            ws.snapshot().unwrap().minimum_reader_version(),
            if adopted { 2 } else { 1 }
        );
        assert_eq!(ws.read("fenced").unwrap().is_some(), adopted);
        let generation = ws.generation().unwrap();
        ws.commit(generation, vec![Change::put("unrelated", json!(3))])
            .unwrap();
        assert_eq!(
            ws.snapshot().unwrap().minimum_reader_version(),
            if adopted { 2 } else { 1 }
        );
    }
}
#[test]
fn malformed_or_future_headers_refuse_before_native_recovery_writes() {
    for bad in [
        json!(null),
        json!(false),
        json!(0),
        json!(1),
        json!(4),
        json!(-1),
        json!(2.5),
        json!("2"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        let mut ws = create_private_workspace(&root).unwrap();
        ws.commit(0, vec![]).unwrap();
        drop(ws);
        let state = root.join(".service-lasso/native-state");
        let mut value: Value =
            serde_json::from_slice(&fs::read(state.join("state.json")).unwrap()).unwrap();
        value["minimumReaderVersion"] = bad;
        let bytes = serde_json::to_vec(&value).unwrap();
        for name in ["state.json", "accepted.json"] {
            fs::write(state.join(name), &bytes).unwrap();
        }
        let before = image(&root);
        assert!(Workspace::open(&root).is_err());
        assert!(image(&root) == before);
    }
}
#[test]
fn decreasing_or_unknown_journal_requirement_refuses_before_cleanup() {
    for next in [None, Some(4)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        let mut ws = create_private_workspace(&root).unwrap();
        ws.commit_observed_with_minimum_reader(0, vec![], 2, |_| {})
            .unwrap();
        drop(ws);
        let state = root.join(".service-lasso/native-state");
        let before: Value =
            serde_json::from_slice(&fs::read(state.join("state.json")).unwrap()).unwrap();
        let mut after = before.clone();
        after["generation"] = json!(2);
        match next {
            Some(v) => after["minimumReaderVersion"] = json!(v),
            None => {
                after
                    .as_object_mut()
                    .unwrap()
                    .remove("minimumReaderVersion");
            }
        }
        fs::write(
            state.join("candidate.json"),
            serde_json::to_vec(&after).unwrap(),
        )
        .unwrap();
        fs::write(
            state.join("journal.json"),
            serde_json::to_vec(
                &json!({"schema":"service-lasso.native-journal.v1","before":before,"after":after}),
            )
            .unwrap(),
        )
        .unwrap();
        let before = image(&root);
        assert!(Workspace::open(&root).is_err());
        assert!(image(&root) == before);
    }
}

#[test]
fn explicit_reconciliation_fence_is_monotonic_and_ordinary_writes_preserve_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let mut ws = create_private_workspace(&root).unwrap();
    ws.commit_observed_with_minimum_reader(0, vec![Change::put("restart", json!(true))], 2, |_| {})
        .unwrap();
    ws.enter_development_reconciliation().unwrap();
    ws.commit_observed_with_minimum_reader(
        1,
        vec![Change::put("reconciliation", json!("prepared"))],
        3,
        |_| {},
    )
    .unwrap();
    let before = image(&root);
    assert!(
        ws.commit_observed_with_minimum_reader(2, vec![], 2, |_| {})
            .is_err()
    );
    assert_eq!(image(&root), before);
    ws.commit(2, vec![Change::put("unrelated", json!(true))])
        .unwrap();
    drop(ws);
    let ws = Workspace::open_existing_development_reconciliation(&root).unwrap();
    assert_eq!(ws.snapshot().unwrap().minimum_reader_version(), 3);
    assert_eq!(ws.read("reconciliation").unwrap(), Some(json!("prepared")));
}

#[test]
fn reconciliation_fence_publication_seams_preserve_commit_point() {
    for phase in [
        CommitPhase::CandidateSynced,
        CommitPhase::JournalSynced,
        CommitPhase::Published,
        CommitPhase::Accepted,
        CommitPhase::Cleaned,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        let mut ws = create_private_workspace(&root).unwrap();
        ws.commit_observed_with_minimum_reader(0, vec![], 2, |_| {})
            .unwrap();
        ws.enter_development_reconciliation().unwrap();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ws
                .commit_observed_with_minimum_reader(
                    1,
                    vec![Change::put("reconciliation", json!("prepared"))],
                    3,
                    |seen| assert_ne!(seen, phase)
                )))
            .is_err()
        );
        drop(ws);
        let mut ws = Workspace::open_existing_development_reconciliation(&root).unwrap();
        let adopted = matches!(
            phase,
            CommitPhase::Published | CommitPhase::Accepted | CommitPhase::Cleaned
        );
        assert_eq!(
            ws.snapshot().unwrap().minimum_reader_version(),
            if adopted { 3 } else { 2 }
        );
        assert_eq!(ws.read("reconciliation").unwrap().is_some(), adopted);
        ws.commit(
            ws.generation().unwrap(),
            vec![Change::put("later", json!(1))],
        )
        .unwrap();
        assert_eq!(
            ws.snapshot().unwrap().minimum_reader_version(),
            if adopted { 3 } else { 2 }
        );
    }
}

struct ProofRoot(Option<tempfile::TempDir>);
impl ProofRoot {
    fn new() -> Self {
        Self(Some(tempfile::tempdir().unwrap()))
    }
    fn path(&self) -> &Path {
        self.0.as_ref().unwrap().path()
    }
}
impl Drop for ProofRoot {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Some(root) = self.0.take()
        {
            eprintln!(
                "Retained reader admission failure {}",
                root.keep().display()
            );
        }
    }
}

#[test]
fn ordinary_reader_two_refuses_after_three_before_any_native_cleanup() {
    for phase in [
        CommitPhase::JournalSynced,
        CommitPhase::Published,
        CommitPhase::Accepted,
        CommitPhase::Cleaned,
    ] {
        let proof = ProofRoot::new();
        let root = proof.path().join("workspace");
        let mut ws = create_private_workspace(&root).unwrap();
        ws.commit_observed_with_minimum_reader(0, vec![], 2, |_| {})
            .unwrap();
        let identity = ws.native_workspace_id().unwrap();
        ws.enter_development_reconciliation().unwrap();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = ws.commit_observed_with_minimum_reader(
                    1,
                    vec![Change::put(
                        "development-proof-without-lifecycle-marker",
                        json!(true),
                    )],
                    3,
                    |seen| {
                        assert_ne!(seen, phase, "controlled reader3 interruption");
                    },
                );
            }))
            .is_err()
        );
        drop(ws);
        let before = image(&root);
        assert!(matches!(Workspace::open(&root), Err(Error::Unsupported)));
        assert_eq!(image(&root), before);
        assert!(matches!(
            Workspace::open_existing(&root),
            Err(Error::Unsupported)
        ));
        assert_eq!(image(&root), before);
        assert!(matches!(
            Workspace::open_bound(&root, &identity),
            Err(Error::Unsupported)
        ));
        assert_eq!(image(&root), before);
        assert!(
            Workspace::inspect_committed(&root, |_| panic!("ordinary inspector admitted reader3"))
                .is_err()
        );
        assert_eq!(image(&root), before);
        let resumed = Workspace::open_existing_development_reconciliation(&root).unwrap();
        assert_eq!(
            resumed.snapshot().unwrap().minimum_reader_version(),
            if phase == CommitPhase::JournalSynced {
                2
            } else {
                3
            }
        );
    }
}

#[test]
fn explicit_development_admission_retains_the_same_exclusive_lease() {
    let proof = ProofRoot::new();
    let root = proof.path().join("workspace");
    let mut ws = create_private_workspace(&root).unwrap();
    ws.commit_observed_with_minimum_reader(0, vec![], 2, |_| {})
        .unwrap();
    let before = image(&root);
    assert!(matches!(
        ws.commit_observed_with_minimum_reader(1, vec![], 3, |_| {}),
        Err(Error::Unsupported)
    ));
    assert_eq!(image(&root), before);
    assert!(matches!(Workspace::open(&root), Err(Error::Busy)));
    ws.enter_development_reconciliation().unwrap();
    assert_eq!(image(&root), before);
    assert!(matches!(Workspace::open(&root), Err(Error::Busy)));
    assert!(matches!(
        Workspace::open_existing_development_reconciliation(&root),
        Err(Error::Busy)
    ));
    ws.commit_observed_with_minimum_reader(1, vec![], 3, |_| {})
        .unwrap();
    ws.commit(2, vec![Change::put("later", json!(true))])
        .unwrap();
    drop(ws);
    let before = image(&root);
    assert!(matches!(Workspace::open(&root), Err(Error::Unsupported)));
    assert_eq!(image(&root), before);
    let ws = Workspace::open_existing_development_reconciliation(&root).unwrap();
    assert_eq!(ws.snapshot().unwrap().minimum_reader_version(), 3);
}

#[test]
fn ordinary_reader_two_still_discards_an_uncommitted_reader_three_candidate() {
    let proof = ProofRoot::new();
    let root = proof.path().join("workspace");
    let mut ws = create_private_workspace(&root).unwrap();
    ws.commit_observed_with_minimum_reader(0, vec![], 2, |_| {})
        .unwrap();
    ws.enter_development_reconciliation().unwrap();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = ws.commit_observed_with_minimum_reader(1, vec![], 3, |phase| {
                assert_ne!(
                    phase,
                    CommitPhase::CandidateSynced,
                    "controlled pre-journal interruption"
                );
            });
        }))
        .is_err()
    );
    drop(ws);
    let before = image(&root);
    let ws = Workspace::open(&root).unwrap();
    assert_eq!(ws.snapshot().unwrap().minimum_reader_version(), 2);
    let after = image(&root);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert!(after[2].is_none() && after[3].is_none());
}
