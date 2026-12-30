//! Exercise durable claims and replay with the complete prior reader.
use lasso_workflows::automation::*;
pub use lasso_workflows::{PlanError, PlannedAction, Result, calendar, plan_action};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
#[path = "fixtures/automation_v2.rs"]
#[allow(dead_code)]
mod previous;
fn error(code: &str, message: &str) -> PlanError {
    PlanError {
        code: code.into(),
        message: message.into(),
    }
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| error("invalid_workflow", key))
}
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "coop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn dir(&self) -> PathBuf {
        self.0.join("ledger")
    }
    fn read(&self) -> Value {
        serde_json::from_slice(&fs::read(self.dir().join("ledger.json")).unwrap()).unwrap()
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
struct Driver<'a> {
    work: &'a Work,
    starts: Vec<(String, usize, u8)>,
    next: Option<Observation>,
    deny: bool,
    cancels: usize,
}
impl<'a> Driver<'a> {
    fn new(w: &'a Work) -> Self {
        Self {
            work: w,
            starts: vec![],
            next: None,
            deny: false,
            cancels: 0,
        }
    }
}
impl CooperativeExecutor for Driver<'_> {
    fn authorize(&mut self, _: &Run, p: &PlannedAction) -> Result<()> {
        if self.deny && p.action_id == "second" {
            return Err(error("denied", "private"));
        }
        Ok(())
    }
    fn start(&mut self, c: Claim<'_>) -> Observation {
        let ledger = self.work.read();
        let r = ledger["runs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == c.run.id)
            .unwrap();
        assert_eq!(r["tasks"][c.task]["status"], "running");
        assert_eq!(r["tasks"][c.task]["attempts"], c.attempt);
        self.starts.push((c.run.id.clone(), c.task, c.attempt));
        Observation::Pending
    }
    fn poll(&mut self, c: Claim<'_>, cancel: bool) -> Observation {
        assert!(self.starts.contains(&(c.run.id.clone(), c.task, c.attempt)));
        if cancel {
            self.cancels += 1;
        }
        self.next.take().unwrap_or(Observation::Pending)
    }
}
impl ActionExecutor for Driver<'_> {
    fn authorize(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        panic!("sync authorization")
    }
    fn execute(&mut self, _: &Value, _: &str, _: &Value) -> Result<()> {
        panic!("sync effect")
    }
}
fn service() -> Value {
    json!({"manifest":{"id":"demo","actions":{"one":{"mode":"command","retrySafe":true},"second":{"mode":"command"},"chain":{"mode":"workflow","steps":[{"id":"first","actionId":"one"},{"id":"after","actionId":"second"}]}}}})
}
fn policy() -> Policy {
    Policy {
        concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
        failure_policy: FailurePolicy::Retry,
    }
}
fn binding() -> Binding {
    Binding {
        epoch: "a".repeat(64),
        owner: "b".repeat(64),
        stored: None,
    }
}
fn submit(e: &mut Engine) -> String {
    e.submit_cooperative(
        "key",
        &service(),
        "chain",
        0,
        Schedule::Interval { every_ms: 60000 },
        policy(),
        binding(),
    )
    .unwrap()
}
#[test]
fn pending_is_not_success_or_recurrence_and_prior_reader_refuses() {
    let w = Work::new();
    let mut d = Driver::new(&w);
    let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
    let id = submit(&mut e);
    let mut cursor = 0;
    for _ in 0..5 {
        assert_eq!(e.tick(90000, &mut d).unwrap(), None);
        e.tick_cooperative(90000, &mut cursor, &mut d).unwrap();
        assert_eq!(submit(&mut e), id);
        assert_eq!(e.runs().len(), 1);
        assert_eq!(e.runs()[0].tasks[1].status, Status::Pending);
    }
    assert_eq!(d.starts.len(), 1);
    for _ in 0..2 {
        d.next = Some(Observation::Succeeded);
        e.tick_cooperative(90000, &mut cursor, &mut d).unwrap();
        if d.starts.len() == 1 {
            e.tick_cooperative(90000, &mut cursor, &mut d).unwrap();
        }
    }
    assert_eq!(d.starts.len(), 2);
    assert_eq!(e.runs()[0].status, Status::Succeeded);
    assert_eq!(e.runs().len(), 2);
    drop(e);
    assert!(previous::Engine::open(&w.dir()).is_err());
    let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
    e.cancel(&id).unwrap();
    assert_eq!(e.runs()[1].status, Status::Cancelled);
    drop(e);
    Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
}
#[test]
fn cancellation_and_revocation_wait_for_cleanup() {
    for revoke in [false, true] {
        let w = Work::new();
        let mut d = Driver::new(&w);
        let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
        let id = submit(&mut e);
        let mut cursor = 0;
        e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
        if revoke {
            d.deny = true;
        } else {
            e.cancel(&id).unwrap();
        }
        e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
        assert_eq!(e.runs()[0].status, Status::Running);
        assert_eq!(d.cancels, 1);
        d.deny = false;
        d.next = Some(Observation::Cancelled);
        e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
        assert_eq!(d.cancels, 2);
        assert_eq!(d.starts.len(), 1);
        assert_eq!(
            e.runs()[0].status,
            if revoke {
                Status::Failed
            } else {
                Status::Cancelled
            }
        );
        drop(e);
        Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
    }
}
#[test]
fn ambiguous_or_interrupted_claim_never_retries_or_recurs() {
    for crash in [false, true] {
        let w = Work::new();
        let mut d = Driver::new(&w);
        let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
        let id = submit(&mut e);
        let mut cursor = 0;
        e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
        if !crash {
            d.next = Some(Observation::Unknown);
            e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
        }
        drop(e);
        let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
        assert_eq!(submit(&mut e), id);
        assert_eq!(e.runs()[0].error.as_deref(), Some("interrupted_effect"));
        assert!(
            e.tick_cooperative(90000, &mut cursor, &mut d)
                .unwrap()
                .is_none()
        );
        assert_eq!(e.runs().len(), 1);
        assert_eq!(d.starts.len(), 1);
    }
}
#[test]
fn definite_retry_is_opt_in_and_epoch_and_owner_are_bound() {
    let w = Work::new();
    let mut d = Driver::new(&w);
    let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
    submit(&mut e);
    for b in [
        Binding {
            owner: "c".repeat(64),
            ..binding()
        },
        Binding {
            epoch: "d".repeat(64),
            ..binding()
        },
    ] {
        assert!(
            e.submit_cooperative(
                "key",
                &service(),
                "chain",
                0,
                Schedule::Interval { every_ms: 60000 },
                policy(),
                b
            )
            .is_err()
        );
    }
    let mut cursor = 0;
    e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
    d.next = Some(Observation::Failed { retry_safe: true });
    e.tick_cooperative(0, &mut cursor, &mut d).unwrap();
    assert!(
        e.tick_cooperative(59999, &mut cursor, &mut d)
            .unwrap()
            .is_none()
    );
    e.tick_cooperative(60000, &mut cursor, &mut d).unwrap();
    assert_eq!(d.starts[1].2, 2);
}

#[test]
fn stripped_binding_changed_owner_and_version_downgrade_refuse_before_dispatch() {
    let w = Work::new();
    let mut e = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
    submit(&mut e);
    e.submit_with_policy(
        "ordinary",
        &service(),
        "chain",
        &json!({}),
        0,
        Schedule::Once,
        policy(),
    )
    .unwrap();
    drop(e);
    let original = w.read();
    assert_eq!(original["version"], 4);
    for edit in 0..4 {
        let mut bad = original.clone();
        match edit {
            0 => bad["version"] = json!(3),
            1 => bad["runs"][0]["cooperative"]["owner"] = json!("c".repeat(64)),
            2 => {
                bad["version"] = json!(2);
                bad["runs"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("cooperative");
            }
            _ => bad["runs"][0]["cooperative"]["extra"] = json!(true),
        }
        fs::write(
            w.dir().join("ledger.json"),
            serde_json::to_vec(&bad).unwrap(),
        )
        .unwrap();
        assert!(Engine::open_checked(&w.dir(), |_| Ok(())).is_err());
        assert_eq!(w.read(), bad);
    }
}

#[test]
fn unchecked_and_rejected_linked_admission_never_recover_or_mutate() {
    let w = Work::new();
    let mut driver = Driver::new(&w);
    let mut engine = Engine::open(&w.dir()).unwrap();
    submit(&mut engine);
    engine.tick_cooperative(0, &mut 0, &mut driver).unwrap();
    drop(engine);
    let ledger = w.dir().join("ledger.json");
    let before = fs::read(&ledger).unwrap();
    assert!(Engine::open(&w.dir()).is_err());
    assert_eq!(fs::read(&ledger).unwrap(), before);
    let lock = w.dir().join("owner.lock");
    let held = w.0.join("held-lock");
    fs::rename(&lock, &held).unwrap();
    assert!(Engine::open(&w.dir()).is_err());
    assert!(!lock.exists());
    assert_eq!(fs::read(&ledger).unwrap(), before);
    fs::rename(&held, &lock).unwrap();
    assert!(
        Engine::open_checked(&w.dir(), |_| Err(error(
            "mismatch",
            "owner coverage mismatch"
        )))
        .is_err()
    );
    assert_eq!(fs::read(&ledger).unwrap(), before);
    let engine = Engine::open_checked(&w.dir(), |_| Ok(())).unwrap();
    assert_eq!(
        engine.runs()[0].error.as_deref(),
        Some("interrupted_effect")
    );
}
