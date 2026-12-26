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
    let mut e = Engine::open(&path).unwrap();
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
            e = Engine::open(&path).unwrap();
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
    let e = Engine::open(&path).unwrap();
    assert_eq!(e.runs().last().unwrap().id, id);
    drop(e);
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
