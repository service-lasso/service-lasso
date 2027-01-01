//! The extracted selection gate stays shared by existing and new callers.
#![cfg(target_os = "linux")]
use lasso_catalog::{Installer, selected_operator_key, verify_fresh_operator_archive};
use serde_json::{Value, json};

fn manifest() -> Value {
    let repo = "service-lasso/service-lasso-cli";
    let tag = "v1";
    let asset = "client.zip";
    json!({"id":"@cli","role":"provider","version":tag,"artifact":{"kind":"archive","source":{"type":"github-release","repo":repo,"tag":tag},"platforms":{"default":{"assetName":asset,"assetUrl":format!("https://github.com/{repo}/releases/download/{tag}/{asset}"),"archiveType":"zip","command":format!("service-lassoctl{}",std::env::consts::EXE_SUFFIX),"sha256":"0".repeat(64)}}}})
}

#[test]
fn invalid_client_selections_refuse_before_offline_cache_mutation() {
    let directory = tempfile::tempdir().unwrap();
    let installer = Installer::new(directory.path()).unwrap();
    let mut cases = Vec::new();
    let mut wrong_role = manifest();
    wrong_role["role"] = json!("service");
    cases.push(wrong_role);
    let mut disabled = manifest();
    disabled["enabled"] = json!(false);
    cases.push(disabled);
    let mut wrong_repo = manifest();
    wrong_repo["artifact"]["source"]["repo"] = json!("other/repo");
    cases.push(wrong_repo);
    let mut wrong_command = manifest();
    wrong_command["artifact"]["platforms"]["default"]["command"] = json!("other");
    cases.push(wrong_command);
    for candidate in cases {
        let existing = installer
            .operator_command(&candidate, "@cli", true)
            .unwrap_err();
        let verifier = verify_fresh_operator_archive(&candidate, "@cli", b"")
            .err()
            .unwrap();
        assert_eq!(existing.to_string(), verifier.to_string());
        let key_error = selected_operator_key(&candidate, "@cli").err().unwrap();
        assert_eq!(existing.to_string(), key_error.to_string());
        assert!(
            std::fs::read_dir(directory.path())
                .unwrap()
                .next()
                .is_none()
        );
    }
}

#[test]
fn validated_pin_changes_exact_key() {
    let first = manifest();
    let mut second = first.clone();
    second["artifact"]["platforms"]["default"]["sha256"] = json!("1".repeat(64));
    let a = selected_operator_key(&first, "@cli").unwrap();
    let b = selected_operator_key(&second, "@cli").unwrap();
    assert_ne!(a.record(), b.record());
    assert_ne!(a.lookup(), b.lookup());
    assert_eq!(
        a.record(),
        selected_operator_key(&first, "@cli").unwrap().record()
    );
    assert!(selected_operator_key(&first, "@tui").is_err());
}
