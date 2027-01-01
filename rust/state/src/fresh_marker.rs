//! Generated-only proof of the proposed physical-index and nonce witness.
use crate::{Error, Result, io};
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Write, path::Path};

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Witness {
    schema: u8,
    nonce: String,
    marker: String,
    root: String,
    parent: String,
    name: String,
}
fn meta_id(meta: &cap_std::fs::Metadata) -> String {
    let mut h = Sha256::new();
    h.update(b"fresh-witness-test-v1\0");
    io::hash_identity(&mut h, meta);
    format!("{:x}", h.finalize())
}
fn dir_id(dir: &Dir) -> Result<String> {
    Ok(meta_id(&dir.dir_metadata()?))
}
fn physical_name(parent: &Dir, root: &Dir) -> Result<String> {
    let mut h = Sha256::new();
    h.update(b"fresh-physical-index-test-v1\0");
    h.update(dir_id(parent)?.as_bytes());
    h.update(dir_id(root)?.as_bytes());
    Ok(format!("physical-{:x}", h.finalize()))
}
fn marker(root: &Dir) -> Result<Option<(String, String)>> {
    let service = match root.open_dir_nofollow(".service-lasso") {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let state = match service.open_dir_nofollow("native-state") {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let Some(raw) = io::read_private(&state, "fresh-operator-v1.json")? else {
        return Ok(None);
    };
    let value = crate::decode_bounded_json(&raw)?;
    let nonce = value.as_str().ok_or(Error::Corrupt)?;
    if nonce.len() != 64
        || !nonce
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err(Error::Corrupt);
    }
    let held = io::open(&state, "fresh-operator-v1.json", false)?;
    let metadata = held.metadata()?;
    let physical = meta_id(&metadata);
    if io::read_private(&state, "fresh-operator-v1.json")?.as_deref() != Some(raw.as_slice())
        || !io::same(
            &metadata,
            &state.symlink_metadata("fresh-operator-v1.json")?,
        )
    {
        return Err(Error::UnsafePath);
    }
    Ok(Some((nonce.to_owned(), physical)))
}
fn init(parent: &Path, name: &str) -> Result<()> {
    init_until(parent, name, |_| Ok(()))
}
fn init_until(parent: &Path, name: &str, mut phase: impl FnMut(&str) -> Result<()>) -> Result<()> {
    let held = io::root(parent)?;
    io::write_new(&held, &format!("intent-{name}"), b"fresh")?;
    phase("intent")?;
    let path = parent.join(name);
    let ws = crate::create_private_workspace(&path)?;
    let root = ws.root.try_clone()?;
    let state = ws.state.try_clone()?;
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| Error::Corrupt)?;
    let nonce = random
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect::<String>();
    let mut created = io::new_file(&state, "fresh-operator-v1.json")?;
    created.write_all(&serde_json::to_vec(&nonce).map_err(|_| Error::Corrupt)?)?;
    created.sync_all()?;
    io::sync_dir(&state)?;
    let created_identity = meta_id(&created.metadata()?);
    phase("marker")?;
    let (nonce, marker) = marker(&root)?.ok_or(Error::Corrupt)?;
    if marker != created_identity {
        return Err(Error::UnsafePath);
    }
    let w = Witness {
        schema: 1,
        nonce,
        marker,
        root: dir_id(&root)?,
        parent: dir_id(&held)?,
        name: name.to_owned(),
    };
    phase("before-index")?;
    io::write_new(
        &held,
        &physical_name(&held, &root)?,
        &serde_json::to_vec(&w).map_err(|_| Error::Corrupt)?,
    )?;
    drop(ws);
    if !lookup(parent, name)? {
        return Err(Error::UnsafePath);
    }
    Ok(())
}
fn lookup(parent: &Path, name: &str) -> Result<bool> {
    let held = io::root(parent)?;
    let root = held.open_dir_nofollow(name)?;
    let record = io::read_private(&held, &physical_name(&held, &root)?)?;
    let Some(record) = record else {
        // A surviving name intent prevents a same-name replacement being adopted.
        if io::read_private(&held, &format!("intent-{name}"))?.is_some() {
            return Err(Error::UnsafePath);
        }
        // A surviving marker forbids silently treating this as legacy.
        if marker(&root)?.is_some() {
            return Err(Error::UnsafePath);
        }
        return Ok(false);
    };
    let witness: Witness =
        serde_json::from_value(crate::decode_bounded_json(&record)?).map_err(|_| Error::Corrupt)?;
    let (nonce, marker) = marker(&root)?.ok_or(Error::Corrupt)?;
    if witness.schema != 1
        || witness.parent != dir_id(&held)?
        || witness.root != dir_id(&root)?
        || witness.name != name
        || witness.nonce != nonce
        || witness.marker != marker
    {
        return Err(Error::UnsafePath);
    }
    if io::read_private(&held, &format!("intent-{name}"))?.as_deref() != Some(b"fresh") {
        return Err(Error::UnsafePath);
    }
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let parent = t.path().join("private");
        io::create_private(&parent).unwrap();
        (t, parent)
    }
    #[test]
    fn marker_replacement_and_rename_refuse() {
        let (_t, parent) = fixture();
        init(&parent, "workspace").unwrap();
        assert!(lookup(&parent, "workspace").unwrap());
        // Current reader accepts the extra witness without recovering or moving it.
        let marker_path =
            parent.join("workspace/.service-lasso/native-state/fresh-operator-v1.json");
        let before = std::fs::read(&marker_path).unwrap();
        drop(crate::Workspace::open_existing(parent.join("workspace")).unwrap());
        assert_eq!(std::fs::read(&marker_path).unwrap(), before);
        assert!(lookup(&parent, "workspace").unwrap());
        std::fs::rename(parent.join("workspace"), parent.join("renamed")).unwrap();
        assert!(lookup(&parent, "renamed").is_err());
        std::fs::rename(parent.join("renamed"), parent.join("workspace")).unwrap();
        let marker = parent.join("workspace/.service-lasso/native-state/fresh-operator-v1.json");
        let bytes = std::fs::read(&marker).unwrap();
        std::fs::rename(&marker, marker.with_extension("old")).unwrap();
        std::fs::write(&marker, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(lookup(&parent, "workspace").is_err());
    }
    #[test]
    fn replacement_workspace_refuses_without_adopting_prior_authority() {
        let (_t, parent) = fixture();
        init(&parent, "workspace").unwrap();
        let old = parent.join("old");
        std::fs::rename(parent.join("workspace"), &old).unwrap();
        let marker = old.join(".service-lasso/native-state/fresh-operator-v1.json");
        let before = std::fs::read(&marker).unwrap();
        drop(crate::create_private_workspace(parent.join("workspace")).unwrap());
        assert!(lookup(&parent, "workspace").is_err());
        assert_eq!(std::fs::read(&marker).unwrap(), before);
    }

    #[test]
    fn restored_copy_refuses_automatic_cache_adoption() {
        fn copy_tree(source: &Path, target: &Path) {
            std::fs::create_dir(target).unwrap();
            #[cfg(unix)]
            {
                std::fs::set_permissions(target, std::fs::metadata(source).unwrap().permissions())
                    .unwrap();
            }
            for entry in std::fs::read_dir(source).unwrap() {
                let source = entry.unwrap().path();
                let target = target.join(source.file_name().unwrap());
                if source.is_dir() {
                    copy_tree(&source, &target);
                } else {
                    std::fs::copy(&source, &target).unwrap();
                    #[cfg(unix)]
                    std::fs::set_permissions(
                        &target,
                        std::fs::metadata(&source).unwrap().permissions(),
                    )
                    .unwrap();
                }
            }
        }
        let (_t, parent) = fixture();
        init(&parent, "workspace").unwrap();
        let original = parent.join("workspace");
        let restored = parent.join("restored");
        let marker = ".service-lasso/native-state/fresh-operator-v1.json";
        let before = std::fs::read(original.join(marker)).unwrap();
        copy_tree(&original, &restored);
        assert_eq!(std::fs::read(restored.join(marker)).unwrap(), before);
        assert!(lookup(&parent, "restored").is_err());
        assert_eq!(std::fs::read(original.join(marker)).unwrap(), before);
        assert!(lookup(&parent, "workspace").unwrap());
    }

    #[test]
    fn tar_restore_to_new_identity_refuses_and_preserves_original() {
        let (temp, parent) = fixture();
        init(&parent, "workspace").unwrap();
        let before = tree(&parent);
        let archive_path = temp.path().join("backup.tar");
        let mut archive = tar::Builder::new(std::fs::File::create(&archive_path).unwrap());
        archive.append_dir_all(".", &parent).unwrap();
        archive.finish().unwrap();
        let restored = temp.path().join("restored");
        io::create_private(&restored).unwrap();
        let mut archive = tar::Archive::new(std::fs::File::open(&archive_path).unwrap());
        archive.unpack(&restored).unwrap();
        assert_eq!(tree(&restored), before);
        assert!(lookup(&restored, "workspace").is_err());
        assert_eq!(tree(&restored), before);
        assert_eq!(tree(&parent), before);
        assert!(lookup(&parent, "workspace").unwrap());
    }

    #[test]
    fn marker_without_published_index_refuses_after_rename() {
        let (_t, parent) = fixture();
        assert!(
            init_until(&parent, "workspace", |phase| if phase == "marker" {
                Err(Error::Corrupt)
            } else {
                Ok(())
            })
            .is_err()
        );
        std::fs::rename(parent.join("workspace"), parent.join("renamed")).unwrap();
        assert!(lookup(&parent, "renamed").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn marker_replacement_before_publication_is_not_enrolled() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, parent) = fixture();
        let result = init_until(&parent, "workspace", |phase| {
            if phase == "marker" {
                let path =
                    parent.join("workspace/.service-lasso/native-state/fresh-operator-v1.json");
                let bytes = std::fs::read(&path).unwrap();
                std::fs::rename(&path, path.with_extension("old")).unwrap();
                std::fs::write(&path, bytes).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            Ok(())
        });
        assert!(result.is_err());
        assert!(lookup(&parent, "workspace").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn marker_replacement_after_check_refuses_published_index() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, parent) = fixture();
        let result = init_until(&parent, "workspace", |phase| {
            if phase == "before-index" {
                let path =
                    parent.join("workspace/.service-lasso/native-state/fresh-operator-v1.json");
                let bytes = std::fs::read(&path).unwrap();
                std::fs::rename(&path, path.with_extension("old")).unwrap();
                std::fs::write(&path, bytes).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            Ok(())
        });
        assert!(result.is_err());
        assert!(lookup(&parent, "workspace").is_err());
    }

    #[test]
    fn missing_and_hardlinked_marker_refuse() {
        let (_t, parent) = fixture();
        init(&parent, "workspace").unwrap();
        let path = parent.join("workspace/.service-lasso/native-state/fresh-operator-v1.json");
        std::fs::hard_link(&path, parent.join("copy")).unwrap();
        assert!(lookup(&parent, "workspace").is_err());
        std::fs::remove_file(parent.join("copy")).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(lookup(&parent, "workspace").is_err());
    }
    fn tree(root: &Path) -> Vec<(std::path::PathBuf, Option<Vec<u8>>)> {
        fn walk(root: &Path, path: &Path, out: &mut Vec<(std::path::PathBuf, Option<Vec<u8>>)>) {
            for entry in std::fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                if path.is_dir() {
                    out.push((relative, None));
                    walk(root, &path, out);
                } else {
                    out.push((relative, Some(std::fs::read(path).unwrap())));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    #[test]
    #[ignore = "requires pinned prior state-fixture and digest"]
    fn prior_reader_preserves_fresh_marker() {
        let prior = std::env::var_os("LASSO_PRIOR_STATE_FIXTURE").expect("prior reader");
        let expected = std::env::var("LASSO_PRIOR_STATE_FIXTURE_SHA256").expect("prior digest");
        let actual = format!("{:x}", Sha256::digest(std::fs::read(&prior).unwrap()));
        assert_eq!(actual, expected);
        let (_t, parent) = fixture();
        init(&parent, "workspace").unwrap();
        let marker = parent.join("workspace/.service-lasso/native-state/fresh-operator-v1.json");
        let before = std::fs::read(&marker).unwrap();
        let before_tree = tree(&parent);
        let held = io::open(
            &io::root(&parent.join("workspace/.service-lasso/native-state")).unwrap(),
            "fresh-operator-v1.json",
            false,
        )
        .unwrap();
        let id = meta_id(&held.metadata().unwrap());
        drop(held);
        let output = std::process::Command::new(prior)
            .arg(parent.join("workspace"))
            .arg("inspect")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(tree(&parent), before_tree);
        assert_eq!(std::fs::read(&marker).unwrap(), before);
        let held = io::open(
            &io::root(&parent.join("workspace/.service-lasso/native-state")).unwrap(),
            "fresh-operator-v1.json",
            false,
        )
        .unwrap();
        assert_eq!(meta_id(&held.metadata().unwrap()), id);
        assert!(lookup(&parent, "workspace").unwrap());
    }
}
