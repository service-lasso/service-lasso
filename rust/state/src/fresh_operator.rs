//! Experimental fresh-cache layout primitives; not used by the launcher.
//! Partial initialization is deliberately retained and must fail closed.
use crate::{Error, Result, io};
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Binding {
    schema: u8,
    parent: String,
    workspace: String,
    cache: String,
}

fn identity(dir: &Dir) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.fresh-operator.identity.v1\0");
    io::hash_identity(&mut hash, &dir.dir_metadata()?);
    Ok(format!("{:x}", hash.finalize()))
}

struct Names {
    parent: PathBuf,
    intent: String,
    sentinel: String,
    cache: String,
}

fn names(workspace: &Path, parent: &Dir) -> Result<Names> {
    if !workspace.is_absolute() {
        return Err(Error::UnsafePath);
    }
    let parent_path = workspace.parent().ok_or(Error::UnsafePath)?;
    let name = workspace
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::UnsafePath)?;
    // Restrict ambiguous names until platform-specific alias proof exists.
    if name.is_empty()
        || name.len() > 80
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::UnsafePath);
    }
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.fresh-operator.selection.v1\0");
    hash.update(identity(parent)?.as_bytes());
    #[cfg(windows)]
    hash.update(name.to_ascii_lowercase().as_bytes());
    #[cfg(not(windows))]
    hash.update(name.as_bytes());
    let key = format!("{:x}", hash.finalize());
    Ok(Names {
        parent: parent_path.to_path_buf(),
        intent: format!(".lasso-layout-{key}"),
        sentinel: format!(".lasso-sentinel-{key}"),
        cache: format!(".lasso-cache-{key}"),
    })
}

/// Initialize only absent private workspace and cache objects. No cleanup is
/// attempted on failure: any surviving sibling causes future resolution to fail.
fn initialize_fresh_operator_layout(workspace: &Path) -> Result<()> {
    let parent = io::root(workspace.parent().ok_or(Error::UnsafePath)?)?;
    let n = names(workspace, &parent)?;
    for path in [
        workspace.to_path_buf(),
        n.parent.join(&n.intent),
        n.parent.join(&n.sentinel),
        n.parent.join(&n.cache),
    ] {
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(Error::UnsafePath),
        }
    }
    io::create_private(&n.parent.join(&n.intent))?;
    let intent = io::child(&parent, &n.intent, false)?;
    io::private_owner(&intent.try_clone()?.into_std_file())?;
    let ws = crate::create_private_workspace(workspace)?;
    drop(ws);
    io::create_private(&n.parent.join(&n.cache))?;
    let root = io::root(workspace)?;
    let cache = io::root(&n.parent.join(&n.cache))?;
    io::private_owner(&root.try_clone()?.into_std_file())?;
    io::private_owner(&cache.try_clone()?.into_std_file())?;
    let value = Binding {
        schema: 1,
        parent: identity(&parent)?,
        workspace: identity(&root)?,
        cache: identity(&cache)?,
    };
    io::write_new(
        &intent,
        "binding.json",
        &serde_json::to_vec(&value).map_err(|_| Error::Corrupt)?,
    )?;
    io::create_private(&n.parent.join(&n.sentinel))?;
    let sentinel = io::child(&parent, &n.sentinel, false)?;
    io::write_new(
        &sentinel,
        "binding.json",
        &serde_json::to_vec(&value).map_err(|_| Error::Corrupt)?,
    )?;
    resolve_fresh_operator_layout(workspace)?.ok_or(Error::Corrupt)?;
    Ok(())
}

/// Resolve a complete binding, or return None only when all sidecars are absent.
/// This alone does not grant execution authority; callers must hold validated
/// objects and pin the executable throughout use.
fn resolve_fresh_operator_layout(workspace: &Path) -> Result<Option<PathBuf>> {
    let parent = io::root(workspace.parent().ok_or(Error::UnsafePath)?)?;
    let n = names(workspace, &parent)?;
    let mut present = [false; 3];
    for (index, name) in [&n.intent, &n.sentinel, &n.cache].iter().enumerate() {
        present[index] = match parent.symlink_metadata(name) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
    }
    if present == [false; 3] {
        return Ok(None);
    }
    if present != [true; 3] {
        return Err(Error::UnsafePath);
    }
    let intent = io::child(&parent, &n.intent, false)?;
    let sentinel = io::child(&parent, &n.sentinel, false)?;
    let cache = io::child(&parent, &n.cache, false)?;
    let root = io::root(workspace)?;
    for dir in [&intent, &sentinel, &cache, &root] {
        io::private_owner(&dir.try_clone()?.into_std_file())?;
    }
    let read = |dir: &Dir| -> Result<Binding> {
        let mut count = 0;
        for entry in dir.entries()? {
            if entry?.file_name() != "binding.json" {
                return Err(Error::UnsafePath);
            }
            count += 1;
        }
        if count != 1 {
            return Err(Error::UnsafePath);
        }
        let raw = io::read_private(dir, "binding.json")?.ok_or(Error::Corrupt)?;
        serde_json::from_value(crate::decode_bounded_json(&raw)?).map_err(|_| Error::Corrupt)
    };
    let first = read(&intent)?;
    let second = read(&sentinel)?;
    if first != second
        || first.schema != 1
        || first.parent != identity(&parent)?
        || first.workspace != identity(&root)?
        || first.cache != identity(&cache)?
    {
        return Err(Error::UnsafePath);
    }
    match root.symlink_metadata(".service-lasso-operators") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(Error::UnsafePath),
    }
    // Rebind named parent and children after the read; this is not a launch fence.
    if identity(&io::root(&n.parent)?)? != first.parent
        || identity(&io::root(workspace)?)? != first.workspace
        || identity(&io::root(&n.parent.join(&n.cache))?)? != first.cache
    {
        return Err(Error::UnsafePath);
    }
    Ok(Some(n.parent.join(n.cache)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_binding_refuses_partial_or_conflicting_state() {
        let parent = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent.path(), std::fs::Permissions::from_mode(0o700))
                .unwrap();
        }
        let workspace = parent.path().join("workspace");
        assert!(resolve_fresh_operator_layout(&workspace).unwrap().is_none());
        initialize_fresh_operator_layout(&workspace).unwrap();
        let cache = resolve_fresh_operator_layout(&workspace).unwrap().unwrap();
        assert!(cache.is_dir());
        assert!(initialize_fresh_operator_layout(&workspace).is_err());
        std::fs::create_dir(workspace.join(".service-lasso-operators")).unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
        std::fs::remove_dir(workspace.join(".service-lasso-operators")).unwrap();
        let parent_dir = io::root(parent.path()).unwrap();
        let n = names(&workspace, &parent_dir).unwrap();
        let extra = parent.path().join(&n.intent).join("unexpected");
        std::fs::write(&extra, b"retained").unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
        assert_eq!(std::fs::read(&extra).unwrap(), b"retained");
        std::fs::remove_file(extra).unwrap();
        std::fs::remove_dir_all(parent.path().join(n.sentinel)).unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
    }
    #[test]
    fn preexisting_data_is_not_adopted() {
        let parent = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent.path(), std::fs::Permissions::from_mode(0o700))
                .unwrap();
        }
        let workspace = parent.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        std::fs::write(workspace.join("keep"), b"unchanged").unwrap();
        assert!(initialize_fresh_operator_layout(&workspace).is_err());
        assert_eq!(std::fs::read(workspace.join("keep")).unwrap(), b"unchanged");
    }
}
