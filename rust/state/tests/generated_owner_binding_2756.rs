//! Generated-only journal study. Synthetic labels confer no authority.
use lasso_state::{Change, Workspace, create_private_workspace};
use serde_json::json;
const KEY: &str = "generated-operator-binding";

fn candidate(
    ws: &mut Workspace,
    expected: u64,
    prepared: Option<(&str, &str, &str)>,
    proposed: Option<(&str, &str, &str)>,
    fenced: bool,
) -> bool {
    let (Some(a), Some(b)) = (prepared, proposed) else {
        return false;
    };
    if a != b || a.0.is_empty() || a.1.is_empty() || a.2.is_empty() {
        return false;
    }
    let Ok(head) = ws.snapshot() else {
        return false;
    };
    if head.generation != expected || head.documents.contains_key(KEY) {
        return false;
    }
    let changes = vec![Change::put(
        KEY,
        json!({"schema":"generated-only-v1", "pair":b.0, "root":b.1, "sibling":b.2}),
    )];
    if fenced {
        ws.commit_observed_with_minimum_reader(expected, changes, 2, |_| {})
            .is_ok()
    } else {
        ws.commit(expected, changes).is_ok()
    }
}

#[test]
fn generated_preconditions_preserve_unrelated_state() {
    for fenced in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let sibling = dir.path().join("sibling");
        std::fs::create_dir(&sibling).unwrap();
        std::fs::write(sibling.join("generated"), b"inert").unwrap();
        let mut ws = create_private_workspace(&root).unwrap();
        ws.commit(0, vec![Change::put("note", json!({"value":"keep"}))])
            .unwrap();
        let prepared = Some(("pair-a", "root-a", "sibling-a"));
        let before = ws.snapshot().unwrap();
        for (generation, left, right) in [
            (1, None, prepared),
            (1, prepared, None),
            (1, prepared, Some(("pair-b", "root-a", "sibling-a"))),
            (1, prepared, Some(("pair-a", "root-b", "sibling-a"))),
            (1, prepared, Some(("pair-a", "root-a", "sibling-b"))),
            (
                1,
                Some(("", "root-a", "sibling-a")),
                Some(("", "root-a", "sibling-a")),
            ),
            (
                1,
                Some(("pair-a", "", "sibling-a")),
                Some(("pair-a", "", "sibling-a")),
            ),
            (
                1,
                Some(("pair-a", "root-a", "")),
                Some(("pair-a", "root-a", "")),
            ),
            (0, prepared, prepared),
        ] {
            assert!(!candidate(&mut ws, generation, left, right, fenced));
            assert_eq!(ws.snapshot().unwrap(), before);
            assert_eq!(std::fs::read(sibling.join("generated")).unwrap(), b"inert");
        }
        assert!(Workspace::open_existing(&root).is_err());
        assert!(candidate(&mut ws, 1, prepared, prepared, fenced));
        let after = ws.snapshot().unwrap();
        assert_eq!(after.generation, 2);
        assert_eq!(after.minimum_reader_version(), if fenced { 2 } else { 1 });
        assert_eq!(after.documents.len(), 2);
        assert_eq!(after.documents.get("note"), Some(&json!({"value":"keep"})));
        assert_eq!(
            after.documents.get(KEY),
            Some(
                &json!({"schema":"generated-only-v1", "pair":"pair-a", "root":"root-a", "sibling":"sibling-a"})
            )
        );
        assert!(!candidate(&mut ws, 2, prepared, prepared, fenced));
        assert_eq!(ws.snapshot().unwrap(), after);
        let conflict = Some(("pair-new", "root-a", "sibling-new"));
        assert!(!candidate(&mut ws, 2, conflict, conflict, fenced));
        assert_eq!(ws.snapshot().unwrap(), after);
        drop(ws);
        let reopened = Workspace::open_existing(&root).unwrap();
        assert_eq!(reopened.snapshot().unwrap(), after);
        assert_eq!(std::fs::read(sibling.join("generated")).unwrap(), b"inert");
    }
}
