//! Private per-worker lifetime guard. A guard alone is never recovery authority.
use crate::{Error, Result, Workspace, io};
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::{fs::File, path::Path};

fn name(token: &str) -> Result<String> {
    if token.len() != 64
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::UnsafePath);
    }
    Ok(format!("worker-guard-{token}"))
}
fn identity(meta: &cap_std::fs::Metadata) -> String {
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.worker-guard.v1\0");
    io::hash_identity(&mut hash, meta);
    format!("{:x}", hash.finalize())
}
impl Workspace {
    /// Create a fresh guard only while the owning workspace lease is held.
    pub fn create_worker_guard(&self, token: &str) -> Result<String> {
        self.verify()?;
        let name = name(token)?;
        io::write_new(&self.state, &name, b"")?;
        let file = io::open_existing_write(&self.state, &name)?;
        let id = identity(&file.metadata()?);
        self.verify()?;
        Ok(id)
    }
}
/// Acquire a matching physical guard. Caller must retain the returned file.
/// Acquiring this lock is evidence only; the journal and service custody are
/// independently required for recovery admission.
pub fn acquire_worker_guard(path: &Path, token: &str, expected: &str) -> Result<File> {
    let root = io::root(path)?;
    let sl = io::child(&root, ".service-lasso", false)?;
    let state = io::child(&sl, "native-state", false)?;
    let name = name(token)?;
    let file = io::open_existing_write(&state, &name)?;
    if identity(&file.metadata()?) != expected {
        return Err(Error::UnsafePath);
    }
    let file = file.into_std();
    file.try_lock_exclusive().map_err(|e| {
        if e.kind() == std::io::ErrorKind::WouldBlock
            || e.raw_os_error() == fs2::lock_contended_error().raw_os_error()
        {
            Error::Busy
        } else {
            Error::Io(e)
        }
    })?;
    let named_root = io::root(path)?;
    let named_sl = io::child(&named_root, ".service-lasso", false)?;
    let named_state = io::child(&named_sl, "native-state", false)?;
    let named_file = io::open_existing_write(&named_state, &name)?;
    if !io::same(&root.dir_metadata()?, &named_root.dir_metadata()?)
        || !io::same(&state.dir_metadata()?, &named_state.dir_metadata()?)
        || !io::same(
            &cap_std::fs::File::from_std(file.try_clone()?).metadata()?,
            &named_file.metadata()?,
        )
    {
        return Err(Error::UnsafePath);
    }
    Ok(file)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_guard_is_exclusively_held() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("workspace");
        let ws = crate::create_private_workspace(&path).unwrap();
        let token = "a".repeat(64);
        let id = ws.create_worker_guard(&token).unwrap();
        assert!(acquire_worker_guard(&path, &token, &"b".repeat(64)).is_err());
        let held = acquire_worker_guard(&path, &token, &id).unwrap();
        assert!(matches!(
            acquire_worker_guard(&path, &token, &id),
            Err(Error::Busy)
        ));
        drop(held);
        assert!(acquire_worker_guard(&path, &token, &id).is_ok());
        assert!(ws.create_worker_guard(&token).is_err());
    }
}
