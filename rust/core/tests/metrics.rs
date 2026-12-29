use lasso_native::runtime::metrics::{KEY, fresh_metrics_document};
use lasso_state::{Change, Workspace};
use serde_json::json;
#[test]
fn fresh_factory_is_read_only_and_can_join_one_atomic_initial_vector() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let mut workspace = lasso_state::create_private_workspace(&root).unwrap();
    let marker = fresh_metrics_document(&workspace).unwrap();
    assert_eq!(marker, json!({"version":1,"state":"pristine"}));
    assert_eq!(workspace.generation().unwrap(), 0);
    assert!(workspace.snapshot().unwrap().documents.is_empty());
    // The initializer composes all documents before its single first commit.
    workspace
        .commit(
            0,
            vec![
                Change::put(KEY, marker.clone()),
                Change::put("generated-initializer-proof", json!({"newRoot":true})),
            ],
        )
        .unwrap();
    assert_eq!(workspace.generation().unwrap(), 1);
    assert!(fresh_metrics_document(&workspace).is_err());
    drop(workspace);
    let workspace = Workspace::open(&root).unwrap();
    assert_eq!(workspace.read(KEY).unwrap(), Some(marker));
    assert!(fresh_metrics_document(&workspace).is_err());
}
#[test]
fn empty_documents_after_prior_commits_cannot_recreate_pristine_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let mut workspace = lasso_state::create_private_workspace(&root).unwrap();
    workspace
        .commit(0, vec![Change::put("prior", json!({"effect":true}))])
        .unwrap();
    workspace.commit(1, vec![Change::delete("prior")]).unwrap();
    assert!(workspace.snapshot().unwrap().documents.is_empty());
    assert!(fresh_metrics_document(&workspace).is_err());
}

use lasso_native::runtime::metrics::{
    Fault, LaunchFailure, LineCounts, MetricsLedger, Observation, Termination,
};
fn ledger() -> MetricsLedger {
    MetricsLedger::from_pristine(
        &json!({"version":1,"state":"pristine"}),
        &"a".repeat(64),
        ["fixture".into()],
    )
    .unwrap()
}
fn counts() -> LineCounts {
    LineCounts {
        combined_entries: 3,
        stdout_lines: 2,
        stderr_lines: 1,
    }
}
fn start(ledger: &mut MetricsLedger, restart: bool) {
    ledger.reserve_launch("fixture", restart).unwrap();
    ledger
        .launched("fixture", 7, "2026-12-23T00:00:00Z")
        .unwrap();
}
#[test]
fn accounting_model_tracks_each_terminal_class_and_does_not_replay_completion() {
    let mut ledger = ledger();
    assert_eq!(
        ledger.projection("fixture", false, None, None).unwrap()["process"]["launchCount"],
        0
    );
    for (index, kind) in [
        Termination::Stopped,
        Termination::Exited,
        Termination::Crashed,
    ]
    .into_iter()
    .enumerate()
    {
        start(&mut ledger, index > 0);
        ledger.observe("fixture", 7, counts(), 5, true).unwrap();
        ledger
            .finished(
                "fixture",
                kind,
                "2020-01-01T00:00:00Z",
                Observation {
                    pid: 7,
                    counts: counts(),
                    elapsed_ms: 10,
                    complete: true,
                },
            )
            .unwrap();
        let before = ledger.document().unwrap();
        assert!(
            ledger
                .finished(
                    "fixture",
                    kind,
                    "2020-01-01T00:00:00Z",
                    Observation {
                        pid: 7,
                        counts: counts(),
                        elapsed_ms: 10,
                        complete: true
                    }
                )
                .is_err()
        );
        assert_eq!(ledger.document().unwrap(), before);
    }
    let view = ledger.projection("fixture", false, None, None).unwrap();
    for (key, value) in [
        ("launchCount", 3),
        ("stopCount", 1),
        ("exitCount", 1),
        ("crashCount", 1),
        ("restartCount", 2),
        ("totalRunDurationMs", 30),
    ] {
        assert_eq!(view["process"][key], value);
    }
    assert_eq!(view["process"]["lastTermination"], "crashed");
    assert_eq!(view["logs"]["current"]["stdoutLines"], 2);
    assert!(view["logs"]["archives"]["count"].is_null());
    assert!(view["process"]["command"].is_null());
    assert_eq!(
        view["provenance"]["durationBasis"],
        "observed-monotonic-ownership"
    );
}
#[test]
fn interrupted_accounting_stays_unavailable_after_durable_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("workspace");
    let mut workspace = lasso_state::create_private_workspace(&root).unwrap();
    let mut ledger = ledger();
    start(&mut ledger, false);
    workspace
        .commit(0, vec![Change::put(KEY, ledger.document().unwrap())])
        .unwrap();
    drop(workspace);
    let workspace = Workspace::open(&root).unwrap();
    let mut recovered = MetricsLedger::decode(workspace.read(KEY).unwrap().unwrap()).unwrap();
    assert!(recovered.projection("fixture", false, None, None).is_err());
    recovered.recover();
    assert!(
        recovered
            .projection("fixture", true, Some(7), Some(1))
            .is_err()
    );
    let mut second = MetricsLedger::decode(recovered.document().unwrap()).unwrap();
    second.recover();
    assert!(
        second
            .projection("fixture", true, Some(7), Some(2))
            .is_err()
    );
}
#[test]
fn source_metadata_and_identity_refusals_are_transactional() {
    let mut ledger = ledger();
    start(&mut ledger, false);
    ledger.observe("fixture", 7, counts(), 10, true).unwrap();
    let before = ledger.document().unwrap();
    for (pid, elapsed, complete) in [(8, 20, true), (7, 9, true), (7, 20, false)] {
        assert!(
            ledger
                .observe("fixture", pid, counts(), elapsed, complete)
                .is_err()
        );
        assert_eq!(ledger.document().unwrap(), before);
    }
    assert!(
        ledger
            .observe("fixture", 7, LineCounts::default(), 20, true)
            .is_err()
    );
    assert!(
        ledger
            .projection("fixture", true, Some(8), Some(20))
            .is_err()
    );
    assert!(
        ledger
            .projection("fixture", true, Some(7), Some(9))
            .is_err()
    );
    ledger
        .mark_service_unavailable("fixture", Fault::IncompleteOutput)
        .unwrap();
    assert!(
        ledger
            .projection("fixture", true, Some(7), Some(20))
            .is_err()
    );
}
#[test]
fn incompatible_missing_and_unsafe_integer_sources_fail_closed() {
    assert!(MetricsLedger::decode(serde_json::Value::Null).is_err());
    assert!(MetricsLedger::decode(json!({"version":1,"state":"pristine"})).is_err());
    let good = ledger().document().unwrap();
    for (key, value) in [
        ("version", json!(2)),
        ("epoch", json!("invalid")),
        ("rawPath", json!("PRIVATE_FIXTURE")),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        assert!(MetricsLedger::decode(bad).is_err());
    }
    let mut bad = good.clone();
    bad["services"]["fixture"]["launchCount"] = json!(9_007_199_254_740_992u64);
    assert!(MetricsLedger::decode(bad).is_err());
    assert!(
        MetricsLedger::from_pristine(
            &json!({"version":1,"state":"pristine"}),
            &"a".repeat(64),
            (0..257).map(|n| format!("fixture{n}"))
        )
        .is_err()
    );
}
#[test]
fn accounting_overflow_refuses_without_partial_terminal_mutation() {
    let mut first = ledger();
    start(&mut first, false);
    first
        .finished(
            "fixture",
            Termination::Stopped,
            "2026-12-23T00:00:01Z",
            Observation {
                pid: 7,
                counts: counts(),
                elapsed_ms: 10,
                complete: true,
            },
        )
        .unwrap();
    let mut value = first.document().unwrap();
    value["services"]["fixture"]["totalRunDurationMs"] = json!(9_007_199_254_740_991u64);
    let mut full = MetricsLedger::decode(value).unwrap();
    start(&mut full, true);
    let before = full.document().unwrap();
    assert!(
        full.finished(
            "fixture",
            Termination::Stopped,
            "2026-12-23T00:00:02Z",
            Observation {
                pid: 7,
                counts: counts(),
                elapsed_ms: 1,
                complete: true
            }
        )
        .is_err()
    );
    assert_eq!(full.document().unwrap(), before);
}

#[test]
fn reserved_launch_failure_requires_classification_and_preserves_other_services() {
    let marker = json!({"version":1,"state":"pristine"});
    let mut ledger =
        MetricsLedger::from_pristine(&marker, &"a".repeat(64), ["fixture".into(), "other".into()])
            .unwrap();
    ledger.reserve_launch("fixture", false).unwrap();
    ledger
        .launch_failed("fixture", LaunchFailure::NotStarted)
        .unwrap();
    assert_eq!(
        ledger.projection("fixture", false, None, None).unwrap()["process"]["launchCount"],
        0
    );
    ledger.reserve_launch("fixture", false).unwrap();
    ledger
        .launch_failed("fixture", LaunchFailure::Uncertain)
        .unwrap();
    assert!(ledger.projection("fixture", false, None, None).is_err());
    assert_eq!(
        ledger.projection("other", false, None, None).unwrap()["process"]["launchCount"],
        0
    );
    let mut reopened = MetricsLedger::decode(ledger.document().unwrap()).unwrap();
    reopened.recover();
    assert!(reopened.projection("fixture", false, None, None).is_err());
    assert!(reopened.projection("other", false, None, None).is_ok());
}

#[test]
fn running_projection_keeps_current_duration_separate_from_completed_total() {
    let mut ledger = ledger();
    start(&mut ledger, false);
    let current = ledger
        .projection("fixture", true, Some(7), Some(30))
        .unwrap();
    assert_eq!(current["process"]["currentRunDurationMs"], 30);
    assert_eq!(current["process"]["totalRunDurationMs"], 0);
    ledger
        .finished(
            "fixture",
            Termination::Stopped,
            "2026-12-23T00:00:01Z",
            Observation {
                pid: 7,
                counts: counts(),
                elapsed_ms: 40,
                complete: true,
            },
        )
        .unwrap();
    start(&mut ledger, true);
    let current = ledger
        .projection("fixture", true, Some(7), Some(10))
        .unwrap();
    assert_eq!(current["process"]["totalRunDurationMs"], 40);
    assert_eq!(current["process"]["currentRunDurationMs"], 10);
}

#[test]
fn exhausted_launch_counter_refuses_before_reservation() {
    let mut original = ledger();
    start(&mut original, false);
    original
        .finished(
            "fixture",
            Termination::Stopped,
            "2026-12-23T00:00:01Z",
            Observation {
                pid: 7,
                counts: counts(),
                elapsed_ms: 1,
                complete: true,
            },
        )
        .unwrap();
    let mut value = original.document().unwrap();
    let row = &mut value["services"]["fixture"];
    row["launchCount"] = json!(9_007_199_254_740_991u64);
    row["stopCount"] = json!(9_007_199_254_740_991u64);
    row["completedLogRuns"] = json!(9_007_199_254_740_990u64);
    let mut full = MetricsLedger::decode(value).unwrap();
    let before = full.document().unwrap();
    assert!(full.reserve_launch("fixture", false).is_err());
    assert_eq!(full.document().unwrap(), before);
}
