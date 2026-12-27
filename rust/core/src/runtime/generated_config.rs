//! Fresh-writer descriptor foundation. No normal Runtime entry or ledger activation yet.
use super::*;
use sha2::{Digest, Sha256};
mod ledger;
mod selected;
mod stage;
mod writer;
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    struct Root(Option<tempfile::TempDir>);
    impl Root {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
            Self(Some(directory))
        }
        fn path(&self) -> &Path {
            self.0.as_ref().unwrap().path()
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            if std::thread::panicking()
                && let Some(directory) = self.0.take()
            {
                let _ = fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700));
                let path = directory.keep();
                eprintln!("Retained generated writer fixture {}", path.display());
            }
        }
    }
    fn config() -> Config {
        Config::parse(
            &json!({"id":"demo","ports":{"service":46217},"config":{"files":[
             {"path":"settings/port","content":"${SERVICE_PORT}"},
             {"path":"settings/nested/private","content":"generated-private-content-canary"}
            ]}}),
        )
        .unwrap()
    }
    #[test]
    fn actual_fresh_writer_facts_and_exclusive_publication() {
        let root = Root::new();
        let cfg = config();
        let mut stage = stage::Stage::write(stage::absolute(root.path()).unwrap(), &cfg).unwrap();
        let facts = stage.facts();
        assert_eq!(facts.len(), 2);
        assert!(facts.iter().all(|f| f.valid()));
        assert!(
            !serde_json::to_string(&facts)
                .unwrap()
                .contains("generated-private-content-canary")
        );
        stage.publish("accepted").unwrap();
        stage.verify().unwrap();
        assert_eq!(
            fs::read(root.path().join("accepted/settings/port")).unwrap(),
            b"46217"
        );
        assert!(root.path().join("accepted/data").is_dir());
        assert!(root.path().join("accepted/.state").is_dir());
    }
    #[test]
    fn existing_generation_is_never_replaced() {
        let root = Root::new();
        fs::create_dir(root.path().join("accepted")).unwrap();
        fs::write(
            root.path().join("accepted/user-owned"),
            b"preserve exact old bytes",
        )
        .unwrap();
        let mut stage =
            stage::Stage::write(stage::absolute(root.path()).unwrap(), &config()).unwrap();
        assert!(stage.publish("accepted").is_err());
        stage.verify().unwrap();
        assert_eq!(
            fs::read(root.path().join("accepted/user-owned")).unwrap(),
            b"preserve exact old bytes"
        );
    }
    #[test]
    fn named_directory_replacement_and_redirect_refuse_publication() {
        for redirect in [false, true] {
            let root = Root::new();
            let mut stage =
                stage::Stage::write(stage::absolute(root.path()).unwrap(), &config()).unwrap();
            let original = root.path().join(&stage.name).join("settings");
            let held = root.path().join("held-settings");
            fs::rename(&original, &held).unwrap();
            if redirect {
                symlink(&held, &original).unwrap();
            } else {
                fs::create_dir(&original).unwrap();
            }
            assert!(stage.verify().is_err());
            assert!(stage.publish("accepted").is_err());
            assert!(!root.path().join("accepted").exists());
            assert_eq!(fs::read(held.join("port")).unwrap(), b"46217");
        }
    }
    #[test]
    fn in_place_growth_shrink_and_restored_bytes_never_reclaim_a_writer_fact() {
        for bytes in [b"different".as_slice(), b"4", b"46217"] {
            let root = Root::new();
            let mut stage =
                stage::Stage::write(stage::absolute(root.path()).unwrap(), &config()).unwrap();
            let file = root.path().join(&stage.name).join("settings/port");
            fs::write(&file, bytes).unwrap();
            assert!(stage.verify().is_err());
            assert!(stage.publish("accepted").is_err());
            assert!(!root.path().join("accepted").exists());
        }
    }
    #[test]
    fn absolute_ancestor_redirect_is_rejected_before_stage_creation() {
        let root = Root::new();
        fs::create_dir(root.path().join("actual")).unwrap();
        symlink(root.path().join("actual"), root.path().join("redirect")).unwrap();
        assert!(stage::absolute(&root.path().join("redirect")).is_err());
        assert_eq!(fs::read_dir(root.path().join("actual")).unwrap().count(), 0);
    }
    #[test]
    fn private_directories_and_owned_parent_are_required() {
        let root = Root::new();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770)).unwrap();
        let result = stage::Stage::write(stage::absolute(root.path()).unwrap(), &config());
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        for relative in ["", "settings", "settings/port"] {
            let root = Root::new();
            let mut stage =
                stage::Stage::write(stage::absolute(root.path()).unwrap(), &config()).unwrap();
            fs::set_permissions(
                root.path().join(&stage.name).join(relative),
                fs::Permissions::from_mode(0o750),
            )
            .unwrap();
            assert!(stage.verify().is_err());
            assert!(stage.publish("accepted").is_err());
            assert!(!root.path().join("accepted").exists());
        }
    }
    #[test]
    fn unexpected_entries_are_not_published() {
        for relative in ["extra", "settings/extra", "data/extra"] {
            let root = Root::new();
            let mut stage =
                stage::Stage::write(stage::absolute(root.path()).unwrap(), &config()).unwrap();
            fs::write(
                root.path().join(&stage.name).join(relative),
                b"unowned entry",
            )
            .unwrap();
            assert!(stage.verify().is_err());
            assert!(stage.publish("accepted").is_err());
            assert!(!root.path().join("accepted").exists());
        }
    }
    #[test]
    fn ambiguous_post_rename_result_is_retained_and_never_republished() {
        let mut root = Root::new();
        let mut stage =
            stage::Stage::write(stage::absolute(root.path()).unwrap(), &config()).unwrap();
        assert!(
            stage
                .publish_after("accepted", || anyhow::bail!("injected post-rename refusal"))
                .is_err()
        );
        assert!(stage.ambiguous());
        assert_eq!(
            fs::read(root.path().join("accepted/settings/port")).unwrap(),
            b"46217"
        );
        assert!(stage.publish("second").is_err());
        assert!(!root.path().join("second").exists());
        let evidence = root.0.take().unwrap().keep();
        fs::write(
            evidence.join("refusal.json"),
            br#"{"postRename":true,"acceptedReceipt":false,"ambiguous":true}"#,
        )
        .unwrap();
        eprintln!(
            "Retained ambiguous generated writer evidence {}",
            evidence.display()
        );
    }
}
