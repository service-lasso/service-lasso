use lasso_workflows::{
    PlanError, Result,
    automation::{ActionExecutor, Engine, Schedule, Status},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "lasso-2246-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
struct NativeFiles {
    root: PathBuf,
    denied: Option<String>,
    crash: bool,
}
impl ActionExecutor for NativeFiles {
    fn authorize(&mut self, _: &Value, action: &str, _: &Value) -> Result<()> {
        if self.denied.as_deref() == Some(action) {
            return Err(PlanError {
                code: "forbidden".into(),
                message: "permission denied".into(),
            });
        }
        Ok(())
    }
    fn execute(&mut self, _: &Value, action: &str, _: &Value) -> Result<()> {
        if action == "fail" {
            return Err(PlanError {
                code: "native_failure".into(),
                message: "controlled failure".into(),
            });
        }
        assert!(["write", "cleanup", "second"].contains(&action));
        // Real, bounded native filesystem effect, deliberately non-idempotent.
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join(action))
            .unwrap();
        f.write_all(b"effect\n").unwrap();
        f.sync_all().unwrap();
        if self.crash {
            std::process::exit(73);
        }
        Ok(())
    }
}
fn service() -> Value {
    json!({"manifest":{"id":"isolated","actions":{
        "write":{"mode":"built-in"},"second":{"mode":"built-in"},"cleanup":{"mode":"built-in"},"fail":{"mode":"built-in"},
        "workflow":{"mode":"workflow","steps":[{"id":"first","actionId":"write"},{"id":"second","actionId":"second"}]},
        "failure":{"mode":"workflow","steps":[{"id":"fail","actionId":"fail"},{"id":"skip","actionId":"second"},{"id":"cleanup","actionId":"cleanup","run":"always"}]}
    }}})
}
#[test]
fn controlled_time_real_schedule_restart_dedupe_and_cancellation() {
    let w = Workspace::new();
    let ledger = w.0.join("ledger");
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    let mut engine = Engine::open(&ledger).unwrap();
    assert_eq!(Engine::open(&ledger).err().unwrap().code, "workflow_busy");
    let s = service();
    let params = json!({});
    let cron = || Schedule::Cron {
        expression: "*/5 * * * *".into(),
        timezone: "UTC".into(),
    };
    let id = engine
        .submit("scheduled", &s, "write", &params, 300_000, cron())
        .unwrap();
    assert_eq!(
        engine
            .submit("scheduled", &s, "write", &params, 300_000, cron())
            .unwrap(),
        id
    );
    assert_eq!(
        engine
            .submit("scheduled", &s, "second", &params, 300_000, cron())
            .unwrap_err()
            .code,
        "idempotency_conflict"
    );
    assert!(engine.tick(299_999, &mut native).unwrap().is_none());
    assert!(!w.0.join("write").exists());
    drop(engine);
    let mut engine = Engine::open(&ledger).unwrap();
    engine.tick(300_000, &mut native).unwrap();
    assert_eq!(fs::read_to_string(w.0.join("write")).unwrap(), "effect\n");
    assert_eq!(engine.runs()[0].status, Status::Succeeded);
    assert!(engine.tick(300_000, &mut native).unwrap().is_none());
    drop(engine);
    let mut engine = Engine::open(&ledger).unwrap();
    let next = engine.runs()[1].id.clone();
    assert_eq!(engine.runs()[1].due_at_ms, 600_000);
    engine.cancel(&next).unwrap();
    drop(engine);
    let mut engine = Engine::open(&ledger).unwrap();
    engine.tick(900_000, &mut native).unwrap();
    assert_eq!(engine.runs()[1].status, Status::Cancelled);
    assert_eq!(fs::read_to_string(w.0.join("write")).unwrap(), "effect\n");
    let id = engine
        .submit("steps", &s, "workflow", &params, 0, Schedule::Once)
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    engine.cancel(&id).unwrap();
    drop(engine);
    let mut engine = Engine::open(&ledger).unwrap();
    assert!(engine.tick(0, &mut native).unwrap().is_none());
    assert!(!w.0.join("second").exists());
    for expression in ["0 1 * * *", "*/0 * * * *", "arbitrary"] {
        assert_eq!(
            engine
                .submit(
                    expression,
                    &s,
                    "write",
                    &params,
                    0,
                    Schedule::Cron {
                        expression: expression.into(),
                        timezone: "UTC".into()
                    }
                )
                .unwrap_err()
                .code,
            "unsupported_schedule"
        );
    }
}
#[test]
fn native_failure_always_steps_and_current_authorization() {
    let w = Workspace::new();
    let mut engine = Engine::open(&w.0.join("ledger")).unwrap();
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: Some("cleanup".into()),
        crash: false,
    };
    let s = service();
    engine
        .submit("deny", &s, "failure", &json!({}), 0, Schedule::Once)
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    assert_eq!(engine.runs()[0].error.as_deref(), Some("forbidden"));
    assert!(!w.0.join("cleanup").exists());
    native.denied = None;
    engine
        .submit("fail", &s, "failure", &json!({}), 0, Schedule::Once)
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    engine.tick(0, &mut native).unwrap();
    assert_eq!(engine.runs()[1].status, Status::Failed);
    assert_eq!(engine.runs()[1].tasks[1].status, Status::Skipped);
    assert_eq!(fs::read_to_string(w.0.join("cleanup")).unwrap(), "effect\n");
    assert!(!w.0.join("second").exists());
    engine
        .submit("revoked", &s, "workflow", &json!({}), 0, Schedule::Once)
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    native.denied = Some("workflow".into());
    engine.tick(0, &mut native).unwrap();
    assert_eq!(engine.runs()[2].error.as_deref(), Some("forbidden"));
    assert!(!w.0.join("second").exists());
}
#[test]
fn interruption_child() {
    let Some(root) = std::env::var_os("LASSO_2246_CRASH_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let mut engine = Engine::open(&root.join("ledger")).unwrap();
    let mut native = NativeFiles {
        root,
        denied: None,
        crash: true,
    };
    engine
        .submit("crash", &service(), "write", &json!({}), 0, Schedule::Once)
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    panic!("child must exit at effect boundary");
}
#[test]
fn uncertain_real_effect_is_not_replayed_after_process_death() {
    let w = Workspace::new();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "interruption_child", "--nocapture"])
        .env("LASSO_2246_CRASH_ROOT", &w.0)
        .env("PATH", "")
        .status()
        .unwrap();
    assert_eq!(child.code(), Some(73));
    let ledger = w.0.join("ledger");
    let bytes = fs::read(ledger.join("ledger.json")).unwrap();
    assert_eq!(
        Engine::inspect_settled(&ledger).unwrap_err().code,
        "workflow_unsettled"
    );
    assert_eq!(fs::read(ledger.join("ledger.json")).unwrap(), bytes);
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    let mut engine = Engine::open(&w.0.join("ledger")).unwrap();
    assert_eq!(
        engine.runs()[0].error.as_deref(),
        Some("interrupted_effect")
    );
    assert!(engine.tick(0, &mut native).unwrap().is_none());
    assert_eq!(fs::read_to_string(w.0.join("write")).unwrap(), "effect\n");
    drop(engine);
    assert_eq!(
        Engine::inspect_settled(&ledger).unwrap_err().code,
        "workflow_unsettled"
    );
}
#[test]
fn corrupt_ledger_fails_closed_and_torn_uncommitted_file_is_ignored() {
    let w = Workspace::new();
    let directory = w.0.join("ledger");
    let mut engine = Engine::open(&directory).unwrap();
    engine
        .submit("one", &service(), "write", &json!({}), 0, Schedule::Once)
        .unwrap();
    drop(engine);
    fs::write(directory.join("ledger.next"), b"{broken").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            directory.join("ledger.next"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    let engine = Engine::open(&directory).unwrap();
    assert_eq!(engine.runs().len(), 1);
    drop(engine);
    let mut ledger: Value =
        serde_json::from_slice(&fs::read(directory.join("ledger.json")).unwrap()).unwrap();
    ledger["runs"][0]["tasks"][0]["requires"] = json!([9999]);
    fs::write(
        directory.join("ledger.json"),
        serde_json::to_vec(&ledger).unwrap(),
    )
    .unwrap();
    assert_eq!(
        Engine::open(&directory).err().unwrap().code,
        "workflow_storage"
    );
    assert!(!w.0.join("write").exists());
}

#[test]
fn interval_enqueue_is_repaired_after_terminal_commit_and_cancel_uses_family() {
    let w = Workspace::new();
    let directory = w.0.join("ledger");
    let mut engine = Engine::open(&directory).unwrap();
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    let root = engine
        .submit(
            "interval",
            &service(),
            "write",
            &json!({}),
            10,
            Schedule::Interval { every_ms: 20 },
        )
        .unwrap();
    engine.tick(10, &mut native).unwrap();
    drop(engine);
    // Controlled crash boundary: terminal record committed, next occurrence not yet committed.
    let path = directory.join("ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    ledger["runs"].as_array_mut().unwrap().truncate(1);
    fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    let mut engine = Engine::open(&directory).unwrap();
    assert!(engine.tick(29, &mut native).unwrap().is_none());
    assert_eq!(engine.runs()[1].due_at_ms, 30);
    engine.cancel(&root).unwrap();
    drop(engine);
    let mut engine = Engine::open(&directory).unwrap();
    assert!(engine.tick(100, &mut native).unwrap().is_none());
    assert_eq!(fs::read_to_string(w.0.join("write")).unwrap(), "effect\n");
}

#[test]
fn family_cancel_survives_missing_successor_and_denial_boundary() {
    let w = Workspace::new();
    let dir = w.0.join("ledger");
    let mut engine = Engine::open(&dir).unwrap();
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    let root = engine
        .submit(
            "family",
            &service(),
            "write",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 10 },
        )
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    drop(engine);
    let path = dir.join("ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    ledger["runs"].as_array_mut().unwrap().truncate(1);
    fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    let mut engine = Engine::open(&dir).unwrap();
    engine.cancel(&root).unwrap();
    drop(engine);
    let mut engine = Engine::open(&dir).unwrap();
    assert!(engine.tick(100, &mut native).unwrap().is_none());
    assert_eq!(engine.runs().len(), 1);
    native.denied = Some("write".into());
    let denied = engine
        .submit(
            "denied-family",
            &service(),
            "write",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 10 },
        )
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    engine.cancel(&denied).unwrap();
    drop(engine);
    native.denied = None;
    let mut engine = Engine::open(&dir).unwrap();
    assert!(engine.tick(100, &mut native).unwrap().is_none());
    assert_eq!(engine.runs().len(), 2);
    assert_eq!(fs::read_to_string(w.0.join("write")).unwrap(), "effect\n");
}
#[test]
fn failed_save_never_acknowledges_uncommitted_idempotency() {
    let w = Workspace::new();
    let dir = w.0.join("ledger");
    let mut engine = Engine::open(&dir).unwrap();
    fs::create_dir(dir.join("ledger.next")).unwrap();
    assert_eq!(
        engine
            .submit(
                "unsaved",
                &service(),
                "write",
                &json!({}),
                0,
                Schedule::Once
            )
            .unwrap_err()
            .code,
        "workflow_storage"
    );
    assert_eq!(
        engine
            .submit(
                "unsaved",
                &service(),
                "write",
                &json!({}),
                0,
                Schedule::Once
            )
            .unwrap_err()
            .code,
        "workflow_storage"
    );
    drop(engine);
    fs::remove_dir(dir.join("ledger.next")).unwrap();
    let engine = Engine::open(&dir).unwrap();
    assert!(engine.runs().is_empty());
}
#[cfg(unix)]
#[test]
fn private_storage_rejects_hardlinks_without_changing_foreign_bytes() {
    use std::os::unix::fs::PermissionsExt;
    let w = Workspace::new();
    let dir = w.0.join("ledger");
    let mut engine = Engine::open(&dir).unwrap();
    let foreign = w.0.join("foreign");
    fs::write(&foreign, b"preserve").unwrap();
    fs::set_permissions(&foreign, fs::Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&foreign, dir.join("ledger.next")).unwrap();
    assert!(
        engine
            .submit(
                "hardlink",
                &service(),
                "write",
                &json!({}),
                0,
                Schedule::Once
            )
            .is_err()
    );
    assert_eq!(fs::read(&foreign).unwrap(), b"preserve");
    drop(engine);
    assert_eq!(Engine::open(&dir).err().unwrap().code, "workflow_storage");
    fs::remove_file(dir.join("ledger.next")).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(Engine::open(&dir).err().unwrap().code, "workflow_storage");
}
#[test]
fn recurrence_capacity_does_not_block_accepted_work() {
    let w = Workspace::new();
    let dir = w.0.join("ledger");
    let mut engine = Engine::open(&dir).unwrap();
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    let root = engine
        .submit(
            "recurring",
            &service(),
            "write",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 10 },
        )
        .unwrap();
    engine.tick(0, &mut native).unwrap();
    let other = engine
        .submit(
            "accepted",
            &service(),
            "second",
            &json!({}),
            0,
            Schedule::Once,
        )
        .unwrap();
    drop(engine);
    let path = dir.join("ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    ledger["runs"].as_array_mut().unwrap().remove(1); // missing next occurrence at capacity
    let template = ledger["runs"][1].clone();
    for i in 3..=1024 {
        let mut run = template.clone();
        run["id"] = json!(format!("run-{i}"));
        run["origin"] = run["id"].clone();
        run["key"] = json!(format!("key-{i}"));
        run["due_at_ms"] = json!(1000);
        ledger["runs"].as_array_mut().unwrap().push(run);
    }
    // Existing other is run-3; make it unique relative to generated records.
    ledger["runs"][1]["id"] = json!("accepted-run");
    ledger["runs"][1]["origin"] = json!("accepted-run");
    fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    let mut engine = Engine::open(&dir).unwrap();
    assert_eq!(
        engine.tick(0, &mut native).unwrap().as_deref(),
        Some("accepted-run")
    );
    assert_eq!(
        engine.runs()[0].schedule_error.as_deref(),
        Some("schedule_capacity")
    );
    assert_eq!(fs::read_to_string(w.0.join("second")).unwrap(), "effect\n");
    engine.cancel(&root).unwrap();
    engine.cancel("run-3").unwrap();
    assert_eq!(engine.runs()[2].status, Status::Cancelled);
    let _ = other;
}

#[test]
fn recurrence_byte_capacity_preserves_accepted_effects_and_cancellation() {
    let w = Workspace::new();
    let dir = w.0.join("ledger");
    let mut engine = Engine::open(&dir).unwrap();
    let mut large = service();
    large["reviewedMetadata"] = json!("x".repeat(220_000));
    let root = engine
        .submit(
            "large-recurring",
            &large,
            "write",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 10 },
        )
        .unwrap();
    let accepted = engine
        .submit(
            "accepted",
            &service(),
            "second",
            &json!({}),
            0,
            Schedule::Once,
        )
        .unwrap();
    let mut rejected = false;
    for i in 0..100 {
        match engine.submit(
            &format!("filler-{i}"),
            &large,
            "write",
            &json!({}),
            1000,
            Schedule::Once,
        ) {
            Ok(_) => (),
            Err(e) => {
                assert_eq!(e.code, "workflow_limit");
                rejected = true;
                break;
            }
        }
    }
    assert!(rejected);
    assert!(engine.runs().len() < 1024);
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    assert_eq!(
        engine.tick(0, &mut native).unwrap().as_deref(),
        Some(root.as_str())
    );
    assert_eq!(
        engine.runs()[0].schedule_error.as_deref(),
        Some("schedule_byte_capacity")
    );
    drop(engine);
    let mut engine = Engine::open(&dir).unwrap();
    assert_eq!(
        engine.tick(0, &mut native).unwrap().as_deref(),
        Some(accepted.as_str())
    );
    engine.cancel(&root).unwrap();
    engine.cancel("run-3").unwrap();
    drop(engine);
    let engine = Engine::open(&dir).unwrap();
    assert_eq!(engine.runs()[2].status, Status::Cancelled);
    assert!(fs::metadata(dir.join("ledger.json")).unwrap().len() <= 16 * 1024 * 1024);
    assert_eq!(fs::read_to_string(w.0.join("second")).unwrap(), "effect\n");
}

#[test]
fn recurrence_keeps_submission_and_latest_slot_beyond_count_and_byte_limits() {
    for (count, padding) in [(1050, 0), (50, 200_000)] {
        let w = Workspace::new();
        let dir = w.0.join("ledger");
        let mut engine = Engine::open(&dir).unwrap();
        let mut native = NativeFiles {
            root: w.0.clone(),
            denied: None,
            crash: false,
        };
        let mut s = service();
        s["description"] = json!("a".repeat(padding));
        let schedule = Schedule::Interval { every_ms: 1000 };
        let root = engine
            .submit("stable", &s, "write", &json!({}), 0, schedule.clone())
            .unwrap();
        let mut cumulative = 0;
        for tick in 0..count {
            let id = engine.tick(tick * 1000, &mut native).unwrap().unwrap();
            assert_eq!(id, format!("run-{}", tick + 1));
            let row = engine.runs().iter().find(|r| r.id == id).unwrap();
            assert_eq!(row.status, Status::Succeeded);
            cumulative += serde_json::to_vec(row).unwrap().len();
            assert!(engine.runs().len() <= 35);
            if tick % 37 == 0 || tick == count - 1 {
                drop(engine);
                engine = Engine::open(&dir).unwrap();
                assert_eq!(
                    engine
                        .submit("stable", &s, "write", &json!({}), 0, schedule.clone())
                        .unwrap(),
                    root
                );
                assert_eq!(
                    engine
                        .submit("stable", &s, "second", &json!({}), 0, schedule.clone())
                        .unwrap_err()
                        .code,
                    "idempotency_conflict"
                );
                assert!(engine.tick(tick * 1000, &mut native).unwrap().is_none());
            }
        }
        if padding > 0 {
            assert!(cumulative > 16 * 1024 * 1024);
        }
        assert_eq!(engine.runs().last().unwrap().due_at_ms, count * 1000);
        engine.cancel(&root).unwrap();
        drop(engine);
        let mut engine = Engine::open(&dir).unwrap();
        assert!(engine.tick(count * 1000, &mut native).unwrap().is_none());
        assert_eq!(
            fs::read_to_string(w.0.join("write"))
                .unwrap()
                .lines()
                .count() as u64,
            count
        );
    }
}

#[test]
fn retirement_never_discards_failed_or_unfinished_steps() {
    let w = Workspace::new();
    let dir = w.0.join("ledger");
    let mut engine = Engine::open(&dir).unwrap();
    let mut native = NativeFiles {
        root: w.0.clone(),
        denied: None,
        crash: false,
    };
    engine
        .submit(
            "stable",
            &service(),
            "write",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 1 },
        )
        .unwrap();
    for tick in 0..46 {
        native.denied = (tick == 4).then(|| "write".into());
        engine.tick(tick, &mut native).unwrap();
    }
    drop(engine);
    let engine = Engine::open(&dir).unwrap();
    let failed = engine.runs().iter().find(|r| r.id == "run-5").unwrap();
    assert_eq!(failed.status, Status::Failed);
    assert_eq!(engine.runs().last().unwrap().status, Status::Pending);
}
