use lasso_native::manifest::*;
use serde_json::{Value, json};
use std::{fs, path::Path};
fn put(root: &Path, id: &str, value: Value) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("service.json"), value.to_string()).unwrap();
}
#[test]
fn catalog_projects_without_installation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services");
    let inv = Inventory::load(&root).unwrap();
    assert!(inv.services.contains_key("@cli") && inv.services.contains_key("@tui"));
    assert_eq!(inv.graph.global().unwrap().len(), inv.services.len());
    assert!(inv.lock().unwrap()["services"].is_array());
}
#[test]
fn dependency_order_disabled_and_manifest_drift() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    put(
        p,
        "web",
        json!({"id":"web","name":"Web","depend_on":["db"]}),
    );
    put(p, "db", json!({"id":"db","name":"DB","enabled":false}));
    assert!(Inventory::load(p).unwrap().order("web").is_err());
    put(p, "db", json!({"id":"db","name":"DB"}));
    let inv = Inventory::load(p).unwrap();
    assert_eq!(inv.order("web").unwrap(), ["db", "web"]);
    let mut lock = inv.lock().unwrap();
    lock["generatedAt"] = json!("2026-12-23T00:00:00Z");
    fs::write(p.join("service-lasso.lock.json"), lock.to_string()).unwrap();
    inv.verify_lock().unwrap();
    lock["services"] = json!([{"serviceId":"ghost"}]);
    fs::write(p.join("service-lasso.lock.json"), lock.to_string()).unwrap();
    assert!(inv.verify_lock().is_err());
    put(p, "alias", json!({"id":"web","name":"mismatch"}));
    assert!(Inventory::load(p).is_err());
}
#[test]
fn portable_names() {
    for id in [
        "@",
        "../escape",
        "..",
        "a/b",
        "a\\b",
        "x.",
        "coN",
        "com1.txt",
        "NUL",
        "bad:one",
        "/tmp",
    ] {
        assert!(part(id).is_err(), "{id}")
    }
}
#[test]
fn duplicate_selectors_fail_closed() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("bad.json");
    fs::write(&p, br#"{"artifact":{"sha256":"one","sha256":"two"}}"#).unwrap();
    assert!(json_file(&p).is_err());
}
