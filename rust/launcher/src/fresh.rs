//! Fresh-layout/catalog composition under the held cooperative guards.
use lasso_catalog::{FreshOperatorCache, Result};
use lasso_state::FreshLayout;
use std::path::Path;

pub(crate) struct FreshSelection {
    layout: FreshLayout,
    cache: FreshOperatorCache,
    services: std::path::PathBuf,
}
impl FreshSelection {
    pub(crate) fn initialize(workspace: &Path, services: &Path) -> Result<Self> {
        lasso_state::fresh_catalog_preflight(workspace, services)?;
        let (layout, (cache, _held)) = lasso_state::initialize_fresh_layout(
            workspace,
            services,
            |dir| {
                lasso_state::fresh_catalog_cache(workspace, &dir, services)?;
                let held = dir.try_clone()?;
                let cache =
                    FreshOperatorCache::initialize(dir).map_err(|_| lasso_state::Error::Corrupt)?;
                Ok((cache, held))
            },
            |(cache, held)| {
                lasso_state::fresh_catalog_cache(workspace, held, services)?;
                cache.verify().map_err(|_| lasso_state::Error::Corrupt)
            },
        )?;
        let selection = Self {
            layout,
            cache,
            services: services.to_path_buf(),
        };
        selection.verify()?;
        Ok(selection)
    }
    pub(crate) fn discover(workspace: &Path, services: &Path) -> Result<Option<Self>> {
        let Some(layout) = lasso_state::discover_fresh_layout(workspace)? else {
            return Ok(None);
        };
        layout.verify_catalog(services)?;
        let cache = FreshOperatorCache::open(layout.cache_directory()?)?;
        let selection = Self {
            layout,
            cache,
            services: services.to_path_buf(),
        };
        selection.verify()?;
        Ok(Some(selection))
    }
    pub(crate) fn prepare(
        &self,
        manifest: &serde_json::Value,
        id: &str,
        offline: bool,
    ) -> Result<lasso_catalog::VerifiedOperatorArchive> {
        self.verify()?;
        let verified = self.cache.prepare(manifest, id, offline, || {
            self.layout
                .verify_catalog(&self.services)
                .map_err(|e| Box::new(e) as _)
        })?;
        self.verify()?;
        Ok(verified)
    }
    pub(crate) fn verify(&self) -> Result<()> {
        self.layout.verify_catalog(&self.services)?;
        self.cache.verify()?;
        self.layout.verify_catalog(&self.services)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    #[ignore = "requires explicitly pinned prior state fixture"]
    fn prior_state_reader_preserves_composed_fresh_layout() {
        use sha2::{Digest, Sha256};
        use std::os::unix::fs::MetadataExt;
        fn tree(
            root: &Path,
            dir: &Path,
            out: &mut std::collections::BTreeMap<std::path::PathBuf, (u32, Vec<u8>)>,
        ) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let metadata = std::fs::symlink_metadata(&path).unwrap();
                assert!(!metadata.file_type().is_symlink());
                let bytes = if metadata.is_dir() {
                    Vec::new()
                } else {
                    std::fs::read(&path).unwrap()
                };
                out.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    (metadata.mode(), bytes),
                );
                if metadata.is_dir() {
                    tree(root, &path, out);
                }
            }
        }
        let prior =
            std::path::PathBuf::from(std::env::var_os("LASSO_PRIOR_STATE_FIXTURE").unwrap());
        let expected = std::env::var("LASSO_PRIOR_STATE_FIXTURE_SHA256").unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(std::fs::read(&prior).unwrap())),
            expected
        );
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("workspace");
        let selected =
            FreshSelection::initialize(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap();
        let native = lasso_state::Workspace::open(&workspace).unwrap();
        native.recover().unwrap();
        drop(native);
        let marker = workspace.join(".service-lasso/native-state/fresh-operator-v1.json");
        let meta = std::fs::metadata(&marker).unwrap();
        let mut before = std::collections::BTreeMap::new();
        tree(tmp.path(), tmp.path(), &mut before);
        let status = std::process::Command::new(prior)
            .arg(&workspace)
            .arg("inspect")
            .status()
            .unwrap();
        assert!(status.success());
        let mut after = std::collections::BTreeMap::new();
        tree(tmp.path(), tmp.path(), &mut after);
        assert_eq!(before, after);
        let current = std::fs::metadata(marker).unwrap();
        assert_eq!((meta.dev(), meta.ino()), (current.dev(), current.ino()));
        selected.verify().unwrap();
    }

    #[test]
    #[ignore = "requires generated private test workspace and retained archives"]
    fn seed_generated_workspace() {
        let source = std::path::PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let workspace = std::path::PathBuf::from(std::env::var_os("LASSO_TEST_WORKSPACE").unwrap());
        let allowed = std::path::PathBuf::from(std::env::var_os("LASSO_TEST_ROOT").unwrap())
            .canonicalize()
            .unwrap();
        assert!(
            allowed
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("lasso-fresh-control-")
        );
        assert!(workspace.canonicalize().unwrap().starts_with(&allowed));
        let selected =
            FreshSelection::discover(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap()
                .unwrap();
        for id in ["@cli", "@tui"] {
            let base = source.join("services").join(id);
            let manifest =
                serde_json::from_slice(&std::fs::read(base.join("service.json")).unwrap()).unwrap();
            let bytes = std::fs::read(base.join("candidate.archive")).unwrap();
            selected
                .cache
                .publish_checked(&manifest, id, &bytes, bytes.len() as u64, || {
                    selected
                        .layout
                        .verify_catalog(&selected.services)
                        .map_err(|e| Box::new(e) as _)
                })
                .unwrap();
        }
        selected.verify().unwrap();
    }

    #[test]
    #[ignore = "requires read-only public release metadata and archive"]
    fn generated_public_cold_prepare() {
        let source = std::path::PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let id = std::env::var("LASSO_COLD_OPERATOR").unwrap();
        let manifest = serde_json::from_slice(
            &std::fs::read(source.join("services").join(&id).join("service.json")).unwrap(),
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let selected =
            FreshSelection::initialize(&tmp.path().join("workspace"), &tmp.path().join("services"))
                .unwrap();
        selected.prepare(&manifest, &id, false).unwrap();
        selected.verify().unwrap();
    }

    #[test]
    #[ignore = "requires generated Core and attached terminal"]
    fn fresh_cache_runs_connected_client() {
        let source = std::path::PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let id = std::env::var("LASSO_COLD_OPERATOR").unwrap();
        let home = std::env::var_os("LASSO_EXEC_HOME").unwrap();
        let origin = std::env::var("LASSO_EXEC_ORIGIN").unwrap();
        let token = std::env::var("LASSO_EXEC_TOKEN").unwrap();
        let base = source.join("services").join(&id);
        let manifest =
            serde_json::from_slice(&std::fs::read(base.join("service.json")).unwrap()).unwrap();
        let bytes = std::fs::read(base.join("candidate.archive")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("workspace");
        let first =
            FreshSelection::initialize(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap();
        first
            .cache
            .publish_checked(&manifest, &id, &bytes, bytes.len() as u64, || {
                first
                    .layout
                    .verify_catalog(&first.services)
                    .map_err(|e| Box::new(e) as _)
            })
            .unwrap();
        drop(first);
        let selected =
            FreshSelection::discover(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap()
                .unwrap();
        let verified = selected.prepare(&manifest, &id, true).unwrap();
        let sealed = crate::sealed::Sealed::from_verified(&verified).unwrap();
        selected.verify().unwrap();
        let status = sealed
            .launch(|cmd| {
                cmd.env_clear()
                    .env("PATH", "")
                    .env("HOME", &home)
                    .env("TERM", "xterm-256color");
                if id == "@cli" {
                    cmd.args(["--core-url", &origin, "operator", "services", "--json"])
                        .env("SERVICE_LASSO_CORE_TOKEN", &token)
                        .stdout(std::process::Stdio::null());
                } else {
                    cmd.args(["--api", &origin, "--no-mouse"])
                        .env("SERVICE_LASSO_API_TOKEN", &token);
                }
            })
            .unwrap();
        assert!(status.success());
        selected.verify().unwrap();
    }

    #[test]
    #[ignore = "requires privately retained catalog-pinned archives"]
    fn pinned_archives_survive_fresh_layout_reopen_offline() {
        let source = std::path::PathBuf::from(std::env::var_os("LASSO_COLD_HOME").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("workspace");
        let first =
            FreshSelection::initialize(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap();
        for id in ["@cli", "@tui"] {
            let base = source.join("services").join(id);
            let manifest: serde_json::Value =
                serde_json::from_slice(&std::fs::read(base.join("service.json")).unwrap()).unwrap();
            let bytes = std::fs::read(base.join("candidate.archive")).unwrap();
            first
                .cache
                .publish_checked(&manifest, id, &bytes, bytes.len() as u64, || {
                    first
                        .layout
                        .verify_catalog(&first.services)
                        .map_err(|e| Box::new(e) as _)
                })
                .unwrap();
        }
        drop(first);
        let reopened =
            FreshSelection::discover(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap()
                .unwrap();
        for id in ["@cli", "@tui"] {
            let base = source.join("services").join(id);
            let manifest =
                serde_json::from_slice(&std::fs::read(base.join("service.json")).unwrap()).unwrap();
            let verified = reopened.prepare(&manifest, id, true).unwrap();
            let sealed = crate::sealed::Sealed::from_verified(&verified).unwrap();
            reopened.verify().unwrap();
            assert!(
                sealed
                    .launch(|cmd| {
                        cmd.arg("--version").stdout(std::process::Stdio::null());
                    })
                    .unwrap()
                    .success()
            );
            reopened.verify().unwrap();
        }
    }

    #[test]
    fn catalog_overlap_refuses_before_creation_and_on_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let legacy = tmp.path().join("legacy");
        std::fs::create_dir(&legacy).unwrap();
        assert!(
            FreshSelection::discover(&legacy, tmp.path())
                .unwrap()
                .is_none()
        );
        std::fs::remove_dir(&legacy).unwrap();
        let workspace = tmp.path().join("workspace");
        assert!(FreshSelection::initialize(&workspace, tmp.path()).is_err());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
        let services = tmp.path().join("services");
        let selected = FreshSelection::initialize(&workspace, &services).unwrap();
        let cache = selected.layout.cache_directory().unwrap();
        use std::os::fd::AsRawFd;
        let cache_path =
            std::fs::read_link(format!("/proc/self/fd/{}", cache.as_raw_fd())).unwrap();
        drop(cache);
        drop(selected);
        assert!(FreshSelection::discover(&workspace, &cache_path).is_err());
        assert!(FreshSelection::discover(&workspace, &cache_path.join("future")).is_err());
        assert!(
            FreshSelection::discover(&workspace, &services)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn real_cache_and_layout_hold_together_across_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("workspace");
        let first =
            FreshSelection::initialize(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap();
        first.verify().unwrap();
        assert!(
            FreshSelection::discover(&workspace, &workspace.parent().unwrap().join("services"))
                .is_err()
        );
        drop(first);
        let reopened =
            FreshSelection::discover(&workspace, &workspace.parent().unwrap().join("services"))
                .unwrap()
                .unwrap();
        reopened.verify().unwrap();
        std::fs::create_dir(workspace.join(".service-lasso-operators")).unwrap();
        assert!(reopened.verify().is_err());
    }
}
