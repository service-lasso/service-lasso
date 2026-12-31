//! Private per-worker lifetime guard. A guard alone is never recovery authority.
use crate::{Error, Result, Workspace, io};
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::{fs::File, path::Path};
/// An exclusively held guard, constructed only by validated acquisition.
pub struct WorkerGuardLease {
    file: File,
}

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
    pub fn worker_guard_marker(&self) -> Result<bool> {
        self.verify()?;
        let raw = io::read_private(&self.state, "native-worker-guard-active")?;
        if raw
            .as_deref()
            .is_some_and(|v| v != b"service-lasso.worker-guard.v1\n")
        {
            return Err(Error::Corrupt);
        }
        Ok(raw.is_some())
    }
    /// Fence journal recovery before publishing the first guard binding.
    pub fn begin_worker_guards(&self) -> Result<()> {
        if !self.worker_guard_marker()? {
            io::write_new(
                &self.state,
                "native-worker-guard-active",
                b"service-lasso.worker-guard.v1\n",
            )?;
        }
        self.verify()
    }
    pub fn end_worker_guards(&self) -> Result<()> {
        if !self.worker_guard_marker()? {
            return Err(Error::Corrupt);
        }
        io::remove(&self.state, "native-worker-guard-active")?;
        self.verify()
    }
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
    /// Remove only the named physical guard while its caller retains the acquired lock.
    pub fn remove_worker_guard(
        &self,
        token: &str,
        expected: &str,
        locked: &WorkerGuardLease,
    ) -> Result<()> {
        self.verify()?;
        let name = name(token)?;
        let current = io::open_existing_write(&self.state, &name)?;
        if identity(&current.metadata()?) != expected
            || !io::same(
                &current.metadata()?,
                &cap_std::fs::File::from_std(locked.file.try_clone()?).metadata()?,
            )
        {
            return Err(Error::UnsafePath);
        }
        io::remove(&self.state, &name)?;
        self.verify()
    }
}
/// Acquire a matching physical guard. Caller must retain the returned file.
/// Acquiring this lock is evidence only; the journal and service custody are
/// independently required for recovery admission.
pub fn acquire_worker_guard(path: &Path, token: &str, expected: &str) -> Result<WorkerGuardLease> {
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
    Ok(WorkerGuardLease { file })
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
    #[test]
    fn marked_incomplete_journal_is_refused_without_recovery() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace");
        let mut ws = crate::create_private_workspace(&path).unwrap();
        ws.commit(
            0,
            vec![crate::Change::put("fixture", serde_json::json!({"x": 1}))],
        )
        .unwrap();
        ws.begin_worker_guards().unwrap();
        drop(ws);
        let candidate = path.join(".service-lasso/native-state/candidate.json");
        std::fs::write(&candidate, b"interrupted evidence").unwrap();
        assert!(Workspace::open_runtime(&path).is_err());
        assert_eq!(std::fs::read(&candidate).unwrap(), b"interrupted evidence");
    }
}
