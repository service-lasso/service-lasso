//! Read-only native-marker observation. This is not workspace admission.
use crate::{Error, Result, io};
use cap_fs_ext::{DirExt, MetadataExt};
use cap_std::fs::{Dir, Metadata};
use std::path::Path;

const MARKERS: [&str; 3] = [
    "native-state",
    "native-instance.json",
    "native-instance.pending.json",
];

/// A transient observation, not permission to initialize or use a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMarkerObservation {
    NativeMarkerPresent,
    NoNativeMarkerObserved,
}

fn valid_identity(meta: &Metadata) -> Result<()> {
    if meta.ino() == 0 {
        return Err(Error::UnsafePath);
    }
    Ok(())
}

fn namespace(root: &Dir) -> Result<Option<Dir>> {
    let named = match root.symlink_metadata(".service-lasso") {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !named.is_dir() || named.file_type().is_symlink() {
        return Err(Error::UnsafePath);
    }
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt as _;
        if named.file_attributes() & 0x400 != 0 {
            return Err(Error::UnsafePath);
        }
    }
    valid_identity(&named)?;
    let held = root
        .open_dir_nofollow(".service-lasso")
        .map_err(|_| Error::UnsafePath)?;
    let current = held.dir_metadata()?;
    valid_identity(&current)?;
    if !io::same(&named, &current) {
        return Err(Error::UnsafePath);
    }
    Ok(Some(held))
}

fn markers(dir: &Dir) -> Result<[bool; 3]> {
    let mut result = [false; 3];
    for (index, name) in MARKERS.iter().enumerate() {
        result[index] = match dir.symlink_metadata(name) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
    }
    Ok(result)
}

/// Observe fixed native markers without creating, repairing or authorizing data.
///
/// The result does not establish legacy validity or exclude concurrent changes.
/// Callers must not use a negative observation as permission to mutate.
pub fn observe_native_markers(path: &Path) -> Result<NativeMarkerObservation> {
    let root = io::root(path)?;
    let root_id = root.dir_metadata()?;
    valid_identity(&root_id)?;
    let first = namespace(&root)?;
    let observed = match &first {
        Some(dir) => markers(dir)?,
        None => [false; 3],
    };
    let second = namespace(&root)?;
    match (&first, &second) {
        (None, None) => (),
        (Some(a), Some(b)) => {
            if !io::same(&a.dir_metadata()?, &b.dir_metadata()?)
                || markers(a)? != observed
                || markers(b)? != observed
            {
                return Err(Error::UnsafePath);
            }
        }
        _ => return Err(Error::UnsafePath),
    }
    let named = io::root(path)?;
    let named_id = named.dir_metadata()?;
    valid_identity(&named_id)?;
    if !io::same(&root_id, &root.dir_metadata()?) || !io::same(&root_id, &named_id) {
        return Err(Error::UnsafePath);
    }
    Ok(if observed.into_iter().any(|present| present) {
        NativeMarkerObservation::NativeMarkerPresent
    } else {
        NativeMarkerObservation::NoNativeMarkerObserved
    })
}
