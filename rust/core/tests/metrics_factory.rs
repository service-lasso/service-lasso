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
