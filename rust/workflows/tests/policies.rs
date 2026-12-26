use lasso_workflows::{
    PlanError, Result,
    automation::{
        ActionExecutor, ConcurrencyPolicy as C, Engine, FailurePolicy as F, Policy, Schedule,
        Status,
    },
    calendar,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "lasso-2279-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn fail(code: &str) -> PlanError {
    PlanError {
        code: code.into(),
        message: "controlled failure".into(),
    }
}
struct Native {
    root: PathBuf,
    remaining: u8,
    attest: bool,
    denied: bool,
    crash: bool,
}
impl Native {
    fn new(w: &Work) -> Self {
        Self {
            root: w.0.clone(),
            remaining: 0,
            attest: true,
            denied: false,
            crash: false,
        }
    }
    fn text(&self) -> String {
        fs::read_to_string(self.root.join("effects")).unwrap_or_default()
    }
}
impl ActionExecutor for Native {
    fn authorize(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        if self.denied {
            Err(fail("permission_denied"))
        } else {
            Ok(())
        }
    }
    fn execute(&mut self, _: &Value, action: &str, _: &Value) -> Result<()> {
        if action == "fail" && self.remaining > 0 {
            self.remaining -= 1;
            return Err(fail("definite_failure"));
        }
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("effects"))
            .unwrap();
        writeln!(f, "{action}").unwrap();
        f.sync_all().unwrap();
        if self.crash {
            std::process::exit(73);
        }
        Ok(())
    }
    fn retry_safe_failure(&mut self, _: &Value, _: &str, _: &Value, e: &PlanError) -> bool {
        self.attest && e.code == "definite_failure"
    }
}
fn service() -> Value {
    json!({"manifest":{"id":"isolated","actions":{
        "first":{"mode":"built-in"},"second":{"mode":"built-in"},"fail":{"mode":"built-in","retrySafe":true},"cleanup":{"mode":"built-in"},
        "workflow":{"mode":"workflow","steps":[{"id":"first","actionId":"first"},{"id":"second","actionId":"second"}]},
        "retry":{"mode":"workflow","steps":[{"id":"first","actionId":"first"},{"id":"failure","actionId":"fail"},{"id":"dependent","actionId":"second"},{"id":"always","actionId":"cleanup","run":"always"}]}
    }}})
}
fn policy(c: C, f: F) -> Policy {
    Policy {
        concurrency_policy: c,
        failure_policy: f,
    }
}
fn submit(
    e: &mut Engine,
    key: &str,
    s: &Value,
    action: &str,
    schedule: Schedule,
    p: Policy,
) -> String {
    e.submit_with_policy(key, s, action, &json!({}), 0, schedule, p)
        .unwrap()
}
#[test]
fn overlap_skip_and_cooperative_parallel_make_distinct_real_effects() {
    for (concurrency, want) in [
        (C::SkipIfRunning, "first\nsecond\n"),
        (C::AllowParallel, "first\nfirst\nsecond\nsecond\n"),
    ] {
        let w = Work::new();
        let mut e = Engine::open(&w.0.join("ledger")).unwrap();
        let mut n = Native::new(&w);
        let s = service();
        let p = policy(concurrency, F::Record);
        let a = submit(&mut e, "a", &s, "workflow", Schedule::Once, p);
        let b = submit(&mut e, "b", &s, "workflow", Schedule::Once, p);
        for _ in 0..5 {
            e.tick(0, &mut n).unwrap();
        }
        assert_eq!(n.text(), want);
        assert_eq!(
            e.runs().iter().find(|r| r.id == a).unwrap().status,
            Status::Succeeded
        );
        assert_eq!(
            e.runs().iter().find(|r| r.id == b).unwrap().status,
            if concurrency == C::SkipIfRunning {
                Status::Skipped
            } else {
                Status::Succeeded
            }
        );
        drop(e);
        let mut e = Engine::open(&w.0.join("ledger")).unwrap();
        assert!(e.tick(0, &mut n).unwrap().is_none());
        assert_eq!(n.text(), want);
    }
}
#[test]
fn declared_overlapping_slots_are_skipped_instead_of_replayed() {
    let w = Work::new();
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    let mut n = Native::new(&w);
    submit(
        &mut e,
        "a",
        &service(),
        "workflow",
        Schedule::Interval { every_ms: 10 },
        policy(C::SkipIfRunning, F::Record),
    );
    e.tick(0, &mut n).unwrap();
    e.tick(10, &mut n).unwrap();
    assert_eq!(
        e.runs().iter().find(|r| r.due_at_ms == 10).unwrap().status,
        Status::Skipped
    );
    assert_eq!(n.text(), "first\nsecond\n");
    e.tick(20, &mut n).unwrap();
    assert_eq!(n.text(), "first\nsecond\nfirst\n");
}
#[test]
fn retry_deadline_attempts_and_successful_siblings_survive_reopen() {
    let w = Work::new();
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    let mut n = Native::new(&w);
    n.remaining = 2;
    submit(
        &mut e,
        "r",
        &service(),
        "retry",
        Schedule::Once,
        policy(C::SkipIfRunning, F::Retry),
    );
    e.tick(0, &mut n).unwrap();
    e.tick(0, &mut n).unwrap();
    assert_eq!(n.text(), "first\n");
    assert_eq!(e.runs()[0].tasks[1].attempts, 1);
    assert!(e.tick(59_999, &mut n).unwrap().is_none());
    drop(e);
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    e.tick(60_000, &mut n).unwrap();
    assert_eq!(e.runs()[0].tasks[1].attempts, 2);
    assert!(e.tick(119_999, &mut n).unwrap().is_none());
    e.tick(120_000, &mut n).unwrap();
    e.tick(120_000, &mut n).unwrap();
    e.tick(120_000, &mut n).unwrap();
    assert_eq!(e.runs()[0].status, Status::Succeeded);
    assert_eq!(e.runs()[0].tasks[1].attempts, 3);
    assert_eq!(n.text(), "first\nfail\nsecond\ncleanup\n");
}
#[test]
fn retry_exhaustion_requires_both_opt_in_and_definite_failure() {
    for (opted, attest, max_attempts) in [(true, true, 3), (false, true, 1), (true, false, 1)] {
        let w = Work::new();
        let mut e = Engine::open(&w.0.join("ledger")).unwrap();
        let mut n = Native::new(&w);
        n.remaining = 9;
        n.attest = attest;
        let mut s = service();
        s["manifest"]["actions"]["fail"]["retrySafe"] = json!(opted);
        submit(
            &mut e,
            "r",
            &s,
            "retry",
            Schedule::Once,
            policy(C::SkipIfRunning, F::Retry),
        );
        for now in [0, 0, 60_000, 120_000, 180_000, 240_000] {
            e.tick(now, &mut n).unwrap();
        }
        assert_eq!(e.runs()[0].status, Status::Failed);
        assert_eq!(e.runs()[0].tasks[1].attempts, max_attempts);
        assert_eq!(n.text(), "first\ncleanup\n");
    }
}
#[test]
fn definite_failure_record_advances_disable_stops_and_cancel_survives_waiting_retry() {
    for failure in [F::Record, F::DisableSchedule] {
        let w = Work::new();
        let mut e = Engine::open(&w.0.join("ledger")).unwrap();
        let mut n = Native::new(&w);
        n.remaining = 1;
        submit(
            &mut e,
            "r",
            &service(),
            "fail",
            Schedule::Interval { every_ms: 10 },
            policy(C::SkipIfRunning, failure),
        );
        e.tick(0, &mut n).unwrap();
        drop(e);
        let mut e = Engine::open(&w.0.join("ledger")).unwrap();
        e.tick(10, &mut n).unwrap();
        if failure == F::Record {
            assert_eq!(n.text(), "fail\n");
        } else {
            assert_eq!(n.text(), "");
            assert_eq!(
                e.runs()[0].schedule_error.as_deref(),
                Some("schedule_disabled")
            );
        }
    }
    let w = Work::new();
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    let mut n = Native::new(&w);
    n.remaining = 1;
    let id = submit(
        &mut e,
        "r",
        &service(),
        "fail",
        Schedule::Once,
        policy(C::SkipIfRunning, F::Retry),
    );
    e.tick(0, &mut n).unwrap();
    e.cancel(&id).unwrap();
    drop(e);
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    assert!(e.tick(60_000, &mut n).unwrap().is_none());
    assert_eq!(n.text(), "");
}
#[test]
fn dst_reopen_and_backwards_clock_never_replay_repeated_wall_slot() {
    let w = Work::new();
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    let mut n = Native::new(&w);
    let due = chrono::DateTime::parse_from_rfc3339("2026-11-01T05:30:00Z")
        .unwrap()
        .timestamp_millis() as u64;
    let schedule = Schedule::Cron {
        expression: "30 1 * * *".into(),
        timezone: "America/New_York".into(),
    };
    e.submit_with_policy(
        "dst",
        &service(),
        "first",
        &json!({}),
        due,
        schedule,
        policy(C::SkipIfRunning, F::Record),
    )
    .unwrap();
    e.tick(due, &mut n).unwrap();
    drop(e);
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    assert!(e.tick(due - 60_000, &mut n).unwrap().is_none());
    assert!(e.tick(due + 3_600_000, &mut n).unwrap().is_none());
    assert_eq!(n.text(), "first\n");
    let next = calendar::next("30 1 * * *", "America/New_York", due).unwrap();
    e.tick(next, &mut n).unwrap();
    assert_eq!(n.text(), "first\nfirst\n");
}
#[test]
fn retry_crash_child() {
    let Ok(root) = std::env::var("LASSO2279_CRASH_ROOT") else {
        return;
    };
    let mut e = Engine::open(&PathBuf::from(&root).join("ledger")).unwrap();
    e.submit_with_policy(
        "crash",
        &service(),
        "fail",
        &json!({}),
        0,
        Schedule::Once,
        policy(C::SkipIfRunning, F::Retry),
    )
    .unwrap();
    let mut n = Native {
        root: root.into(),
        remaining: 0,
        attest: true,
        denied: false,
        crash: true,
    };
    e.tick(0, &mut n).unwrap();
}
#[test]
fn uncertain_retry_safe_effect_is_never_retried_after_process_death() {
    let w = Work::new();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "retry_crash_child"])
        .env("LASSO2279_CRASH_ROOT", &w.0)
        .env("PATH", "")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    let mut e = Engine::open(&w.0.join("ledger")).unwrap();
    let mut n = Native::new(&w);
    assert_eq!(n.text(), "fail\n");
    assert_eq!(e.runs()[0].status, Status::Failed);
    assert_eq!(e.runs()[0].error.as_deref(), Some("interrupted_effect"));
    assert!(e.tick(60_000, &mut n).unwrap().is_none());
    assert_eq!(n.text(), "fail\n");
}
