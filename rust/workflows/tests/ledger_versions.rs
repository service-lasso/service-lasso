//! Actual immutable v1 ledger reader from develop 7dfc7197. Only the shared,
//! unchanged planner/error helpers are supplied by this harness. The complete
//! old automation reader/schema and version guard are compiled without edits.
use lasso_workflows::automation::{ConcurrencyPolicy, Engine, FailurePolicy, Policy, Schedule};
pub use lasso_workflows::{PlanError, PlannedAction, Result, plan_action};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
#[allow(dead_code)]
#[path = "fixtures/automation_v1.rs"]
mod old;
fn error(code: &str, message: &str) -> PlanError {
    PlanError {
        code: code.into(),
        message: message.into(),
    }
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| error("invalid_workflow", key))
}
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "lasso-2279-schema-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn ledger(&self) -> PathBuf {
        self.0.join("ledger/ledger.json")
    }
    fn version(&self) -> u64 {
        serde_json::from_slice::<Value>(&fs::read(self.ledger()).unwrap()).unwrap()["version"]
            .as_u64()
            .unwrap()
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
struct Native(PathBuf);
impl Native {
    fn effect(&self) -> Result<()> {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.0.join("effects"))
            .unwrap();
        writeln!(f, "effect").unwrap();
        f.sync_all().unwrap();
        Ok(())
    }
}
impl lasso_workflows::automation::ActionExecutor for Native {
    fn authorize(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        Ok(())
    }
    fn execute(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        self.effect()
    }
}
impl old::ActionExecutor for Native {
    fn authorize(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        Ok(())
    }
    fn execute(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        self.effect()
    }
}
fn service() -> Value {
    json!({"manifest":{"id":"isolated","actions":{"write":{"mode":"built-in","retrySafe":true}}}})
}
#[test]
fn legacy_submission_round_trips_actual_old_and_new_readers_without_upgrade() {
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut native = Native(w.0.clone());
    let mut legacy = old::Engine::open(&dir).unwrap();
    legacy
        .submit(
            "old",
            &service(),
            "write",
            &json!({}),
            0,
            old::Schedule::Once,
        )
        .unwrap();
    drop(legacy);
    let mut current = Engine::open(&dir).unwrap();
    assert_eq!(w.version(), 1);
    assert_eq!(
        current
            .submit("old", &service(), "write", &json!({}), 0, Schedule::Once)
            .unwrap(),
        "run-1"
    );
    current.tick(0, &mut native).unwrap();
    drop(current);
    let mut legacy = old::Engine::open(&dir).unwrap();
    assert!(legacy.tick(0, &mut native).unwrap().is_none());
    drop(legacy);
    let mut current = Engine::open(&dir).unwrap();
    current
        .submit(
            "new-legacy",
            &service(),
            "write",
            &json!({}),
            0,
            Schedule::Once,
        )
        .unwrap();
    drop(current);
    let mut legacy = old::Engine::open(&dir).unwrap();
    legacy.tick(0, &mut native).unwrap();
    drop(legacy);
    assert_eq!(w.version(), 1);
    assert_eq!(
        fs::read_to_string(w.0.join("effects")).unwrap(),
        "effect\neffect\n"
    );
}
#[test]
fn actual_old_reader_refuses_policy_v2_without_rewriting_or_effects() {
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut e = Engine::open(&dir).unwrap();
    e.submit_with_policy(
        "new",
        &service(),
        "write",
        &json!({}),
        0,
        Schedule::Once,
        Policy {
            concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
            failure_policy: FailurePolicy::Retry,
        },
    )
    .unwrap();
    drop(e);
    assert_eq!(w.version(), 2);
    let bytes = fs::read(w.ledger()).unwrap();
    assert_eq!(
        old::Engine::open(&dir).err().unwrap().code,
        "workflow_storage"
    );
    assert_eq!(fs::read(w.ledger()).unwrap(), bytes);
    assert!(!w.0.join("effects").exists());
    let mut e = Engine::open(&dir).unwrap();
    e.tick(0, &mut Native(w.0.clone())).unwrap();
    assert_eq!(fs::read_to_string(w.0.join("effects")).unwrap(), "effect\n");
}
#[test]
fn policy_records_cannot_be_relabelled_as_v1() {
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut e = Engine::open(&dir).unwrap();
    e.submit_with_policy(
        "new",
        &service(),
        "write",
        &json!({}),
        0,
        Schedule::Once,
        Policy {
            concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
            failure_policy: FailurePolicy::Retry,
        },
    )
    .unwrap();
    drop(e);
    let mut record: Value = serde_json::from_slice(&fs::read(w.ledger()).unwrap()).unwrap();
    record["version"] = json!(1);
    fs::write(w.ledger(), serde_json::to_vec(&record).unwrap()).unwrap();
    assert_eq!(Engine::open(&dir).err().unwrap().code, "workflow_storage");
    assert!(!w.0.join("effects").exists());
}

#[test]
fn immutable_previous_reader_and_refused_policy_admission_preserve_v1() {
    use sha2::{Digest, Sha256};
    let fixture = std::str::from_utf8(include_bytes!("fixtures/automation_v1.rs"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        format!("{:x}", Sha256::digest(fixture)),
        "95aa779b127758aab88535057955a3df1a4448338f10ff6e54c870a1e77db144"
    );
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut e = Engine::open(&dir).unwrap();
    e.submit("base", &service(), "write", &json!({}), 0, Schedule::Once)
        .unwrap();
    let bytes = fs::read(w.ledger()).unwrap();
    assert!(
        e.submit_with_policy(
            "bad",
            &service(),
            "missing",
            &json!({}),
            0,
            Schedule::Once,
            Policy {
                concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
                failure_policy: FailurePolicy::Retry
            }
        )
        .is_err()
    );
    assert_eq!(w.version(), 1);
    assert_eq!(fs::read(w.ledger()).unwrap(), bytes);
}

#[test]
fn disabled_family_state_requires_v2_and_consistent_known_references() {
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut e = Engine::open(&dir).unwrap();
    e.submit("base", &service(), "write", &json!({}), 0, Schedule::Once)
        .unwrap();
    drop(e);
    let mut v1: Value = serde_json::from_slice(&fs::read(w.ledger()).unwrap()).unwrap();
    v1["disabled_families"] = json!(["run-1"]);
    fs::write(w.ledger(), serde_json::to_vec(&v1).unwrap()).unwrap();
    assert_eq!(Engine::open(&dir).err().unwrap().code, "workflow_storage");
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut e = Engine::open(&dir).unwrap();
    e.submit_with_policy(
        "disable",
        &service(),
        "write",
        &json!({}),
        0,
        Schedule::Interval { every_ms: 10 },
        Policy {
            concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
            failure_policy: FailurePolicy::DisableSchedule,
        },
    )
    .unwrap();
    struct Denied;
    impl lasso_workflows::automation::ActionExecutor for Denied {
        fn authorize(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
            Err(error("permission_denied", "denied"))
        }
        fn execute(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
            panic!("denied action executed")
        }
    }
    e.tick(0, &mut Denied).unwrap();
    drop(e);
    let valid: Value = serde_json::from_slice(&fs::read(w.ledger()).unwrap()).unwrap();
    drop(Engine::open(&dir).unwrap());
    for kind in [
        "unknown",
        "duplicate",
        "no-failure",
        "wrong-policy",
        "active-child",
        "missing-origin",
    ] {
        let mut bad = valid.clone();
        match kind {
            "unknown" => bad["disabled_families"] = json!(["run-missing"]),
            "duplicate" => bad["disabled_families"] = json!(["run-1", "run-1"]),
            "no-failure" => bad["runs"][0]["status"] = json!("succeeded"),
            "wrong-policy" => bad["runs"][0]["policy"]["failurePolicy"] = json!("record"),
            "active-child" => bad["runs"][1]["status"] = json!("pending"),
            "missing-origin" => {
                bad["runs"].as_array_mut().unwrap().remove(0);
            }
            _ => unreachable!(),
        }
        fs::write(w.ledger(), serde_json::to_vec(&bad).unwrap()).unwrap();
        assert_eq!(
            Engine::open(&dir).err().unwrap().code,
            "workflow_storage",
            "{kind}"
        );
    }
    assert!(!w.0.join("effects").exists());
}

#[test]
fn retired_prefix_survives_legacy_refusal_staged_interruption_and_new_submission() {
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut native = Native(w.0.clone());
    let mut engine = Engine::open(&dir).unwrap();
    let root = engine
        .submit(
            "stable",
            &service(),
            "write",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 1 },
        )
        .unwrap();
    for tick in 0..40 {
        engine.tick(tick, &mut native).unwrap();
    }
    drop(engine);
    assert_eq!(w.version(), 3);
    let bytes = fs::read(w.ledger()).unwrap();
    assert!(old::Engine::open(&dir).is_err());
    assert_eq!(fs::read(w.ledger()).unwrap(), bytes);
    // A staged but unrenamed candidate cannot replace accepted custody.
    fs::copy(w.ledger(), dir.join("ledger.next")).unwrap();
    let mut engine = Engine::open(&dir).unwrap();
    assert!(engine.tick(39, &mut native).unwrap().is_none());
    assert_eq!(engine.tick(40, &mut native).unwrap().unwrap(), "run-41");
    engine
        .submit_with_policy(
            "fresh",
            &service(),
            "write",
            &json!({}),
            50,
            Schedule::Once,
            Policy {
                concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
                failure_policy: FailurePolicy::Record,
            },
        )
        .unwrap();
    drop(engine);
    assert_eq!(w.version(), 3);
    let mut ledger: Value = serde_json::from_slice(&fs::read(w.ledger()).unwrap()).unwrap();
    ledger["retired"][&root] = json!(100);
    let corrupt = serde_json::to_vec(&ledger).unwrap();
    fs::write(w.ledger(), &corrupt).unwrap();
    assert!(Engine::open(&dir).is_err());
    assert_eq!(fs::read(w.ledger()).unwrap(), corrupt);
    assert_eq!(
        fs::read_to_string(w.0.join("effects"))
            .unwrap()
            .lines()
            .count(),
        41
    );
}

#[test]
fn removing_one_of_two_retired_boundaries_cannot_backfill_the_family() {
    let w = Work::new();
    let dir = w.0.join("ledger");
    let mut native = Native(w.0.clone());
    let mut engine = Engine::open(&dir).unwrap();
    for name in ["first", "second"] {
        engine
            .submit(
                name,
                &service(),
                "write",
                &json!({}),
                0,
                Schedule::Interval { every_ms: 1 },
            )
            .unwrap();
    }
    for tick in 0..40 {
        for _ in 0..2 {
            engine.tick(tick, &mut native).unwrap().unwrap();
        }
    }
    drop(engine);
    let mut ledger: Value = serde_json::from_slice(&fs::read(w.ledger()).unwrap()).unwrap();
    let retired = ledger["retired"].as_object_mut().unwrap();
    assert_eq!(retired.len(), 2);
    retired.remove("run-1").unwrap();
    fs::write(w.ledger(), serde_json::to_vec(&ledger).unwrap()).unwrap();
    assert!(Engine::open(&dir).is_err());
    assert_eq!(
        fs::read_to_string(w.0.join("effects"))
            .unwrap()
            .lines()
            .count(),
        80
    );
}
