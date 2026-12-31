//! Experimental fresh-cache layout primitives; not used by the launcher.
//! Partial initialization is deliberately retained and must fail closed.
use crate::{Error, Result, io};
#[cfg(windows)]
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;
use fs2::FileExt;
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

fn supported_name(workspace: &Path) -> bool {
    workspace
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            !name.is_empty()
                && name.len() <= 80
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

fn names(workspace: &Path, parent: &Dir, selected: &str) -> Result<Names> {
    if !workspace.is_absolute() {
        return Err(Error::UnsafePath);
    }
    let parent_path = workspace.parent().ok_or(Error::UnsafePath)?;
    let name = selected;
    if !supported_name(Path::new(name)) {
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
    initialize_using(workspace, parent, || {}, || {}, |_| {}, |_| Ok(()))
}

fn initialize_using(
    workspace: &Path,
    parent: Dir,
    after_hold: impl FnOnce(),
    after_check: impl FnOnce(),
    after_root: impl FnOnce(&Dir),
    mut phase: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let selected = workspace
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::UnsafePath)?;
    let n = names(workspace, &parent, selected)?;
    after_hold();
    let workspace_name = workspace.file_name().ok_or(Error::UnsafePath)?;
    for name in [
        workspace_name,
        n.intent.as_ref(),
        n.sentinel.as_ref(),
        n.cache.as_ref(),
    ] {
        match parent.symlink_metadata(name) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(Error::UnsafePath),
        }
    }
    let check = |root: Option<&Dir>| -> Result<()> {
        if !io::same(
            &parent.dir_metadata()?,
            &io::root(&n.parent)?.dir_metadata()?,
        ) {
            return Err(Error::UnsafePath);
        }
        if let Some(root) = root {
            let named = io::child(
                &parent,
                workspace_name.to_str().ok_or(Error::UnsafePath)?,
                false,
            )?;
            if !io::same(&root.dir_metadata()?, &named.dir_metadata()?) {
                return Err(Error::UnsafePath);
            }
        }
        Ok(())
    };
    check(None)?;
    after_check();
    let intent = io::new_directory(&parent, n.intent.as_ref())?;
    phase("intent")?;
    check(None)?;
    let root = io::new_directory(&parent, workspace_name)?;
    phase("root")?;
    after_root(&root);
    check(Some(&root))?;
    let service = io::new_directory(&root, ".service-lasso".as_ref())?;
    check(Some(&root))?;
    let state = io::new_directory(&service, "native-state".as_ref())?;
    check(Some(&root))?;
    let lease = io::new_file(&state, "lease")?.into_std();
    lease.try_lock_exclusive().map_err(|_| Error::Busy)?;
    let ws = crate::Workspace {
        path: workspace.to_path_buf(),
        root,
        state,
        lease,
        broker_native: None,
        _not_sync: std::marker::PhantomData,
    };
    ws.verify()?;
    check(Some(&ws.root))?;
    ws.recover()?;
    let root = ws.root.try_clone()?;
    phase("state")?;
    drop(ws);
    check(Some(&root))?;
    let cache = io::new_directory(&parent, n.cache.as_ref())?;
    phase("cache")?;
    io::private_owner(&root.try_clone()?.into_std_file())?;
    io::private_owner(&cache.try_clone()?.into_std_file())?;
    let value = Binding {
        schema: 1,
        parent: identity(&parent)?,
        workspace: identity(&root)?,
        cache: identity(&cache)?,
    };
    check(Some(&root))?;
    io::write_new(
        &intent,
        "binding.json",
        &serde_json::to_vec(&value).map_err(|_| Error::Corrupt)?,
    )?;
    phase("binding")?;
    check(Some(&root))?;
    let sentinel = io::new_directory(&parent, n.sentinel.as_ref())?;
    phase("sentinel")?;
    check(Some(&root))?;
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
    if workspace
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(Error::UnsafePath);
    }
    // Legacy discovery does not require a user-owned parent. Traversal errors
    // are not absence; any sidecar requires strict parent/object authority.
    let parent = io::traverse(workspace.parent().ok_or(Error::UnsafePath)?)?;
    resolve_using(workspace, parent, || {})
}

fn resolve_using(
    workspace: &Path,
    parent: Dir,
    after_hold: impl FnOnce(),
) -> Result<Option<PathBuf>> {
    after_hold();
    let check_parent = || -> Result<()> {
        let named = io::traverse(workspace.parent().ok_or(Error::UnsafePath)?)?;
        if !io::same(&parent.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    };
    check_parent()?;
    // Windows can expose a second (8.3) spelling for an existing directory.
    // Bind the normalized name to the same held physical workspace before use.
    #[cfg(windows)]
    let selected = match parent.symlink_metadata(workspace.file_name().ok_or(Error::UnsafePath)?) {
        Ok(_) => {
            let held = parent.open_dir_nofollow(workspace.file_name().ok_or(Error::UnsafePath)?)?;
            let canonical = std::fs::canonicalize(workspace)?;
            let canonical_held = io::catalog_root(&canonical)?;
            if !io::same(&held.dir_metadata()?, &canonical_held.dir_metadata()?) {
                return Err(Error::UnsafePath);
            }
            check_parent()?;
            canonical
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Error::UnsafePath)?
                .to_owned()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => workspace
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(Error::UnsafePath)?
            .to_owned(),
        Err(e) => return Err(e.into()),
    };
    #[cfg(not(windows))]
    let selected = workspace
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned();
    // Fresh v1 never initializes unsupported canonical names.
    if !supported_name(Path::new(&selected)) {
        check_parent()?;
        return Ok(None);
    }
    let n = names(workspace, &parent, &selected)?;
    let mut present = [false; 3];
    for (index, name) in [&n.intent, &n.sentinel, &n.cache].iter().enumerate() {
        present[index] = match parent.symlink_metadata(name) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
    }
    if present == [false; 3] {
        check_parent()?;
        return Ok(None);
    }
    if present != [true; 3] {
        return Err(Error::UnsafePath);
    }
    io::owner(&parent.try_clone()?.into_std_file())?;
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
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("private");
        io::create_private(&parent).unwrap();
        let workspace = parent.as_path().join("workspace");
        assert!(resolve_fresh_operator_layout(&workspace).unwrap().is_none());
        initialize_fresh_operator_layout(&workspace).unwrap();
        let cache = resolve_fresh_operator_layout(&workspace).unwrap().unwrap();
        assert!(cache.is_dir());
        assert!(initialize_fresh_operator_layout(&workspace).is_err());
        std::fs::create_dir(workspace.join(".service-lasso-operators")).unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
        std::fs::remove_dir(workspace.join(".service-lasso-operators")).unwrap();
        let parent_dir = io::root(parent.as_path()).unwrap();
        let n = names(&workspace, &parent_dir, "workspace").unwrap();
        let extra = parent.as_path().join(&n.intent).join("unexpected");
        std::fs::write(&extra, b"retained").unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
        assert_eq!(std::fs::read(&extra).unwrap(), b"retained");
        std::fs::remove_file(extra).unwrap();
        std::fs::remove_dir_all(parent.as_path().join(n.sentinel)).unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn replaced_parent_never_mutates_the_replacement() {
        use std::os::unix::fs::PermissionsExt;
        let outer = tempfile::tempdir().unwrap();
        let original = outer.path().join("parent");
        let moved = outer.path().join("moved");
        std::fs::create_dir(&original).unwrap();
        std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o700)).unwrap();
        let held = io::root(&original).unwrap();
        let workspace = original.join("workspace");
        let result = initialize_using(
            &workspace,
            held,
            || {
                std::fs::rename(&original, &moved).unwrap();
                std::fs::create_dir(&original).unwrap();
                std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o700))
                    .unwrap();
                std::fs::write(original.join("foreign"), b"keep").unwrap();
            },
            || {},
            |_| {},
            |_| Ok(()),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(original.join("foreign")).unwrap(), b"keep");
        assert_eq!(std::fs::read_dir(&original).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&moved).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn replaced_parent_never_selects_legacy_fallback() {
        let outer = tempfile::tempdir().unwrap();
        let original = outer.path().join("parent");
        let moved = outer.path().join("moved");
        std::fs::create_dir(&original).unwrap();
        let held = io::traverse(&original).unwrap();
        let workspace = original.join("workspace");
        let result = resolve_using(&workspace, held, || {
            std::fs::rename(&original, &moved).unwrap();
            std::fs::create_dir(&original).unwrap();
            std::fs::write(original.join("foreign"), b"keep").unwrap();
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(original.join("foreign")).unwrap(), b"keep");
        assert_eq!(std::fs::read_dir(&original).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&moved).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn rename_after_check_preserves_only_inert_owned_intent() {
        use std::os::unix::fs::PermissionsExt;
        let outer = tempfile::tempdir().unwrap();
        let original = outer.path().join("parent");
        let moved = outer.path().join("moved");
        std::fs::create_dir(&original).unwrap();
        std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o700)).unwrap();
        let held = io::root(&original).unwrap();
        let workspace = original.join("workspace");
        let result = initialize_using(
            &workspace,
            held,
            || {},
            || {
                std::fs::rename(&original, &moved).unwrap();
                std::fs::create_dir(&original).unwrap();
                std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o700))
                    .unwrap();
                std::fs::write(original.join("foreign"), b"keep").unwrap();
            },
            |_| {},
            |_| Ok(()),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(original.join("foreign")).unwrap(), b"keep");
        assert_eq!(std::fs::read_dir(&original).unwrap().count(), 1);
        let entries: Vec<_> = std::fs::read_dir(&moved).unwrap().collect();
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0]
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".lasso-layout-")
        );
        assert_eq!(
            std::fs::read_dir(entries[0].as_ref().unwrap().path())
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn concurrent_state_entry_is_not_adopted() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("private");
        io::create_private(&parent).unwrap();
        let held = io::root(parent.as_path()).unwrap();
        let workspace = parent.as_path().join("workspace");
        let result = initialize_using(
            &workspace,
            held,
            || {},
            || {},
            |root| {
                root.create_dir(".service-lasso").unwrap();
            },
            |_| Ok(()),
        );
        assert!(result.is_err());
        assert!(workspace.join(".service-lasso").is_dir());
        assert_eq!(
            std::fs::read_dir(workspace.join(".service-lasso"))
                .unwrap()
                .count(),
            0
        );
    }

    fn tree(path: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        fn visit(root: &Path, path: &Path, out: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
            for entry in std::fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                if path.is_dir() {
                    out.push((relative, None));
                    visit(root, &path, out);
                } else {
                    out.push((relative, Some(std::fs::read(path).unwrap())));
                }
            }
        }
        let mut result = Vec::new();
        visit(path, path, &mut result);
        result.sort();
        result
    }

    #[test]
    fn interrupted_initialization_never_resolves_or_cleans() {
        for stop in ["intent", "root", "state", "cache", "binding", "sentinel"] {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            io::create_private(&parent).unwrap();
            let held = io::root(parent.as_path()).unwrap();
            let workspace = parent.as_path().join("workspace");
            let result = initialize_using(
                &workspace,
                held,
                || {},
                || {},
                |_| {},
                |phase| {
                    if phase == stop {
                        Err(Error::UnsafePath)
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(result.is_err(), "{stop}");
            let before = tree(parent.as_path());
            assert!(!before.is_empty(), "{stop}");
            assert!(resolve_fresh_operator_layout(&workspace).is_err(), "{stop}");
            assert_eq!(tree(parent.as_path()), before, "{stop}");
        }
    }

    #[test]
    fn exited_initializer_leaves_refused_partial_state() {
        if let Some(parent) = std::env::var_os("LASSO_FRESH_STOP_PARENT") {
            let parent = PathBuf::from(parent);
            let stop = std::env::var("LASSO_FRESH_STOP_PHASE").unwrap();
            let held = io::root(&parent).unwrap();
            let workspace = parent.join("workspace");
            let _ = initialize_using(
                &workspace,
                held,
                || {},
                || {},
                |_| {},
                |phase| {
                    if phase == stop {
                        std::process::exit(73);
                    }
                    Ok(())
                },
            );
            panic!("phase not reached");
        }
        for stop in ["intent", "root", "state", "cache", "binding", "sentinel"] {
            let temp = tempfile::tempdir().unwrap();
            let parent = temp.path().join("private");
            io::create_private(&parent).unwrap();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "fresh_operator::tests::exited_initializer_leaves_refused_partial_state",
                    "--nocapture",
                ])
                .env("LASSO_FRESH_STOP_PARENT", &parent)
                .env("LASSO_FRESH_STOP_PHASE", stop)
                .output()
                .unwrap();
            assert_eq!(child.status.code(), Some(73), "{stop}");
            let before = tree(&parent);
            assert!(!before.is_empty(), "{stop}");
            assert!(
                resolve_fresh_operator_layout(&parent.join("workspace")).is_err(),
                "{stop}"
            );
            assert_eq!(tree(&parent), before, "{stop}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn root_owned_parent_preserves_legacy_cache_on_absence() {
        use std::os::unix::fs::MetadataExt;
        let parent = Path::new("/tmp");
        assert_eq!(std::fs::metadata(parent).unwrap().uid(), 0);
        let workspace = tempfile::Builder::new()
            .prefix("lassolegacy")
            .tempdir_in(parent)
            .unwrap();
        let cache = workspace.path().join(".service-lasso-operators");
        std::fs::create_dir(&cache).unwrap();
        std::fs::write(cache.join("retained"), b"historical").unwrap();
        assert!(
            resolve_fresh_operator_layout(workspace.path())
                .unwrap()
                .is_none()
        );
        assert_eq!(
            std::fs::read(cache.join("retained")).unwrap(),
            b"historical"
        );
    }

    #[cfg(unix)]
    #[test]
    fn legacy_name_outside_fresh_v1_restriction_is_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("legacy workspace");
        std::fs::create_dir(&workspace).unwrap();
        let cache = workspace.join(".service-lasso-operators");
        std::fs::create_dir(&cache).unwrap();
        std::fs::write(cache.join("keep"), b"historical").unwrap();
        assert!(resolve_fresh_operator_layout(&workspace).unwrap().is_none());
        assert_eq!(std::fs::read(cache.join("keep")).unwrap(), b"historical");
    }

    #[cfg(windows)]
    #[test]
    fn windows_aliases_resolve_one_physical_cache() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("private");
        io::create_private(&parent).unwrap();
        let workspace = parent.join("longworkspacenameforcache");
        initialize_fresh_operator_layout(&workspace).unwrap();
        let expected = resolve_fresh_operator_layout(&workspace).unwrap().unwrap();
        let expected = io::root(&expected).unwrap();
        let uppercase = PathBuf::from(workspace.to_str().unwrap().to_ascii_uppercase());
        let result = resolve_fresh_operator_layout(&uppercase).unwrap().unwrap();
        assert!(io::same(
            &expected.dir_metadata().unwrap(),
            &io::root(&result).unwrap().dir_metadata().unwrap()
        ));
        let wide: Vec<u16> = workspace.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut output = vec![0u16; 32768];
        let len =
            unsafe { GetShortPathNameW(wide.as_ptr(), output.as_mut_ptr(), output.len() as u32) }
                as usize;
        assert!(len > 0 && len < output.len());
        let short = PathBuf::from(std::ffi::OsString::from_wide(&output[..len]));
        let result = resolve_fresh_operator_layout(&short).unwrap().unwrap();
        assert!(io::same(
            &expected.dir_metadata().unwrap(),
            &io::root(&result).unwrap().dir_metadata().unwrap()
        ));
        if short.to_string_lossy().contains('~') {
            println!("short-name alias exercised");
        } else {
            println!("short-name unavailable on this volume");
        }
    }

    #[test]
    fn discovery_errors_and_orphan_cache_refuse() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("private");
        io::create_private(&parent).unwrap();
        let workspace = parent.join("workspace");
        let invalid_parent = parent.join("file");
        std::fs::write(&invalid_parent, b"keep").unwrap();
        assert!(resolve_fresh_operator_layout(&invalid_parent.join("workspace")).is_err());
        initialize_fresh_operator_layout(&workspace).unwrap();
        let held = io::root(&parent).unwrap();
        let n = names(&workspace, &held, "workspace").unwrap();
        let cache = parent.join(&n.cache);
        std::fs::write(cache.join("keep"), b"retained").unwrap();
        std::fs::remove_dir_all(parent.join(&n.intent)).unwrap();
        std::fs::remove_dir_all(parent.join(&n.sentinel)).unwrap();
        let before = tree(&parent);
        assert!(resolve_fresh_operator_layout(&workspace).is_err());
        assert_eq!(tree(&parent), before);
        assert_eq!(std::fs::read(cache.join("keep")).unwrap(), b"retained");
    }

    #[test]
    fn preexisting_data_is_not_adopted() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("private");
        io::create_private(&parent).unwrap();
        let workspace = parent.as_path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        std::fs::write(workspace.join("keep"), b"unchanged").unwrap();
        assert!(initialize_fresh_operator_layout(&workspace).is_err());
        assert_eq!(std::fs::read(workspace.join("keep")).unwrap(), b"unchanged");
    }
}
