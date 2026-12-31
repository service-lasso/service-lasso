use lasso_workflows::{PlannedAction, Result, automation::*};
use serde_json::json;
use std::{collections::BTreeSet, fs};
#[derive(Default)]
struct Effects(BTreeSet<String>);
impl CooperativeExecutor for Effects {
    fn authorize(&mut self, _: &Run, _: &PlannedAction) -> Result<()> {
        Ok(())
    }
    fn start(&mut self, c: Claim<'_>) -> Observation {
        assert!(self.0.insert(c.run.id.clone()));
        Observation::Succeeded
    }
    fn poll(&mut self, _: Claim<'_>, _: bool) -> Observation {
        panic!("no pending effect")
    }
}
#[test]
fn mixed_retirement_preserves_proof_across_interrupted_owner_commit() {
    let path = std::env::temp_dir().join(format!("lasso-2464-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let path = path.join("ledger");
    let mut e = Engine::open_checked(&path, |_| Ok(())).unwrap();
    let service = json!({"manifest":{"id":"demo","actions":{"task":{"mode":"command"}}}});
    let binding = Binding {
        epoch: "a".repeat(64),
        owner: "b".repeat(64),
        stored: None,
    };
    let policy = Policy {
        concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
        failure_policy: FailurePolicy::Record,
    };
    let interval = Schedule::Interval { every_ms: 1 };
    let root = e
        .submit_cooperative(
            "test",
            &service,
            "task",
            0,
            interval.clone(),
            policy,
            binding.clone(),
        )
        .unwrap();
    let mut cursor = 0;
    let mut effects = Effects::default();
    let mut seal = None;
    let mut seen = 0;
    for n in 0..1050 {
        e.tick_cooperative(n, &mut cursor, &mut effects).unwrap();
        let interrupted = n == 17;
        let result = e.retire_owned(|family, old, next, rows| {
            assert_eq!(old, seal.as_deref());
            assert_eq!(family.len(), 64);
            assert_eq!(rows.len(), 1);
            seal = Some(next.to_owned());
            seen += 1;
            if interrupted {
                return Err(lasso_workflows::PlanError {
                    code: "interrupted".into(),
                    message: String::new(),
                });
            }
            Ok(())
        });
        assert_eq!(result.is_err(), interrupted);
        if interrupted || n % 75 == 0 {
            drop(e);
            e = Engine::open_checked(&path, |_| Ok(())).unwrap();
            if let Some(h) = &seal {
                let proofs = e.coverage_floors().unwrap();
                let chain = proofs.values().next().unwrap();
                assert_eq!(chain.last(), Some(h));
                if interrupted {
                    assert_ne!(chain.first(), Some(h));
                    e.retire_owned(|_, _, next, _| {
                        assert_eq!(next, h);
                        Ok(())
                    })
                    .unwrap();
                }
            }
        }
        assert!(e.runs().len() <= 3);
    }
    assert_eq!(effects.0.len(), 1050);
    assert_eq!(seen, 1049);
    assert_eq!(
        e.submit_cooperative("test", &service, "task", 0, interval, policy, binding)
            .unwrap(),
        root
    );
    e.cancel(&root).unwrap();
    let id = e
        .submit("manual", &service, "task", &json!({}), 1051, Schedule::Once)
        .unwrap();
    assert_eq!(id, "run-1052");
    drop(e);
    let e = Engine::open_checked(&path, |_| Ok(())).unwrap();
    assert_eq!(e.runs().last().unwrap().id, id);
    drop(e);
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[derive(Default)]
struct Legacy(usize);
impl ActionExecutor for Legacy {
    fn authorize(&mut self, _: &serde_json::Value, _: &str, _: &serde_json::Value) -> Result<()> {
        Ok(())
    }
    fn execute(&mut self, _: &serde_json::Value, _: &str, _: &serde_json::Value) -> Result<()> {
        self.0 += 1;
        Ok(())
    }
}

#[test]
fn two_owned_families_and_an_unbound_recurrence_keep_separate_floors() {
    let root = std::env::temp_dir().join(format!("lasso-mixed-2464-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let p = root.join("ledger");
    let mut e = Engine::open_checked(&p, |_| Ok(())).unwrap();
    let policy = Policy {
        concurrency_policy: ConcurrencyPolicy::SkipIfRunning,
        failure_policy: FailurePolicy::Record,
    };
    let mut roots = vec![];
    for name in ["one", "two"] {
        let service = json!({"manifest":{"id":name,"actions":{"task":{"mode":"command"}}}});
        roots.push(
            e.submit_cooperative(
                name,
                &service,
                "task",
                0,
                Schedule::Interval { every_ms: 1 },
                policy,
                Binding {
                    epoch: "a".repeat(64),
                    owner: "b".repeat(64),
                    stored: None,
                },
            )
            .unwrap(),
        );
    }
    let service = json!({"manifest":{"id":"legacy","actions":{"read":{"mode":"built-in"}}}});
    let legacy = e
        .submit(
            "passive",
            &service,
            "read",
            &json!({}),
            0,
            Schedule::Interval { every_ms: 1 },
        )
        .unwrap();
    let mut old = Legacy::default();
    let mut effects = Effects::default();
    let mut floors = std::collections::BTreeMap::<String, String>::new();
    let mut cursor = 0;
    for n in 0..70 {
        for _ in 0..2 {
            e.tick_cooperative(n, &mut cursor, &mut effects).unwrap();
        }
        e.tick(n, &mut old).unwrap();
        e.retire_owned(|family, previous, next, _| {
            assert_eq!(floors.get(family).map(String::as_str), previous);
            floors.insert(family.into(), next.into());
            Ok(())
        })
        .unwrap();
        if n == 35 {
            drop(e);
            e = Engine::open_checked(&p, |_| Ok(())).unwrap();
        }
    }
    assert_eq!(old.0, 70);
    assert_eq!(effects.0.len(), 140);
    assert_eq!(floors.len(), 2);
    for id in roots.iter().chain([&legacy]) {
        e.cancel(id).unwrap();
    }
    drop(e);
    let mut e = Engine::open_checked(&p, |_| Ok(())).unwrap();
    for (family, proof) in e.coverage_floors().unwrap() {
        assert_eq!(floors.get(&family), proof.first());
    }
    assert!(e.tick(90, &mut old).unwrap().is_none());
    assert!(
        e.tick_cooperative(90, &mut cursor, &mut effects)
            .unwrap()
            .is_none()
    );
    drop(e);
    fs::remove_dir_all(root).unwrap();
}
