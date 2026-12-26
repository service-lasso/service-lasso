//! Legacy-visible lifecycle exclusion, granted only by retained file custody.
use crate::{Error, Result, io, native_instance::root_identity};
use cap_std::fs::{Dir, File};
use serde::{Deserialize, Serialize};
use std::{
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
const NAME: &str = "workspace-command.lock";
const RECOVERY: &str = "workspace-command.lock.recovery";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    pid: u32,
    nonce: String,
    created_at: String,
    native_custody: String,
    workspace_id: String,
}
pub struct CommandCustody {
    path: PathBuf,
    root: Dir,
    sl: Dir,
    file: File,
    record: Record,
}
impl CommandCustody {
    /// Never reclaims an existing lock or interprets an old process identifier.
    pub fn create(path: &Path, nonce: &str) -> Result<Self> {
        valid_nonce(nonce)?;
        let root = io::root(path)?;
        let sl = io::child(&root, ".service-lasso", false)?;
        if io::read_private(&sl, RECOVERY)?.is_some() {
            return Err(Error::Busy);
        }
        let record = Record {
            pid: std::process::id(),
            nonce: nonce.into(),
            created_at: "1970-01-01T00:00:00.000Z".into(),
            native_custody: "service-lasso.native-command.pending.v1".into(),
            workspace_id: root_identity(&root)?,
        };
        io::write_new(
            &sl,
            NAME,
            &serde_json::to_vec(&record).map_err(|_| Error::Corrupt)?,
        )?;
        let file = io::open_existing_write(&sl, NAME)?;
        let claim = Self {
            path: path.into(),
            root,
            sl,
            file,
            record,
        };
        claim.verify()?;
        if io::read_private(&claim.sl, RECOVERY)?.is_some() {
            return Err(Error::Busy);
        }
        Ok(claim)
    }
    /// Executed by the exact gateway before opening a runtime or recovering work.
    pub fn receive(path: &Path, nonce: &str, parent: u32) -> Result<Self> {
        valid_nonce(nonce)?;
        let root = io::root(path)?;
        let sl = io::child(&root, ".service-lasso", false)?;
        let raw = io::read_private(&sl, NAME)?.ok_or(Error::Corrupt)?;
        let record: Record = serde_json::from_value(crate::decode_bounded_json(&raw)?)
            .map_err(|_| Error::Corrupt)?;
        if record.pid != parent
            || record.nonce != nonce
            || record.native_custody != "service-lasso.native-command.pending.v1"
            || record.workspace_id != root_identity(&root)?
        {
            return Err(Error::UnsafePath);
        }
        let file = io::open_existing_write(&sl, NAME)?;
        let mut claim = Self {
            path: path.into(),
            root,
            sl,
            file,
            record,
        };
        // Use the actual legacy recovery sentinel to serialize handoff with its
        // stale-lock recovery. Failure means no runtime admission is attempted.
        let mut recovery = claim.record.clone();
        recovery.pid = std::process::id();
        io::write_new(
            &claim.sl,
            RECOVERY,
            &serde_json::to_vec(&recovery).map_err(|_| Error::Corrupt)?,
        )?;
        let result = (|| {
            claim.verify()?;
            claim.record.pid = std::process::id();
            claim.record.native_custody = "service-lasso.native-command.owner.v1".into();
            claim.file.seek(SeekFrom::Start(0))?;
            claim.file.set_len(0)?;
            claim
                .file
                .write_all(&serde_json::to_vec(&claim.record).map_err(|_| Error::Corrupt)?)?;
            claim.file.sync_all()?;
            claim.verify()
        })();
        let expected = serde_json::to_vec(&recovery).map_err(|_| Error::Corrupt)?;
        if io::read_private(&claim.sl, RECOVERY)?.as_deref() != Some(expected.as_slice()) {
            return Err(Error::UnsafePath);
        }
        io::remove(&claim.sl, RECOVERY)?;
        result?;
        Ok(claim)
    }
    pub fn verify(&self) -> Result<()> {
        let named = io::root(&self.path)?;
        let sl = io::child(&named, ".service-lasso", false)?;
        if !io::same(&self.root.dir_metadata()?, &named.dir_metadata()?)
            || !io::same(&self.sl.dir_metadata()?, &sl.dir_metadata()?)
            || !io::same(&self.file.metadata()?, &sl.symlink_metadata(NAME)?)
        {
            return Err(Error::UnsafePath);
        }
        let raw = io::read_private(&sl, NAME)?.ok_or(Error::Corrupt)?;
        let current: Record = serde_json::from_value(crate::decode_bounded_json(&raw)?)
            .map_err(|_| Error::Corrupt)?;
        if current != self.record || current.workspace_id != root_identity(&named)? {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
    pub fn admitted(&self, path: &Path) -> Result<()> {
        if self.path != path
            || self.record.pid != std::process::id()
            || self.record.native_custody != "service-lasso.native-command.owner.v1"
        {
            return Err(Error::UnsafePath);
        }
        self.verify()
    }
    pub fn nonce(&self) -> &str {
        &self.record.nonce
    }
}
impl Drop for CommandCustody {
    fn drop(&mut self) {
        // A handed-off or replaced claim must not touch even the recovery name.
        if self.verify().is_err() {
            return;
        }
        // Once handed to a child, the wrapper's old record no longer matches.
        let raw = match serde_json::to_vec(&self.record) {
            Ok(raw) => raw,
            Err(_) => return,
        };
        if io::write_new(&self.sl, RECOVERY, &raw).is_err() {
            return;
        }
        if self.verify().is_ok() {
            let _ = io::remove(&self.sl, NAME);
        }
        if io::read_private(&self.sl, RECOVERY)
            .ok()
            .flatten()
            .as_deref()
            == Some(raw.as_slice())
        {
            let _ = io::remove(&self.sl, RECOVERY);
        }
    }
}
fn valid_nonce(value: &str) -> Result<()> {
    if value.len() != 32
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::Corrupt);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace");
        drop(crate::create_private_workspace(&path).unwrap());
        (root, path)
    }
    #[test]
    fn handoff_is_explicit_and_old_wrapper_cannot_retire_owner() {
        let (_root, path) = fixture();
        let nonce = "a".repeat(32);
        let parent = CommandCustody::create(&path, &nonce).unwrap();
        assert!(parent.admitted(&path).is_err());
        assert!(CommandCustody::create(&path, &"b".repeat(32)).is_err());
        assert!(CommandCustody::receive(&path, &"b".repeat(32), std::process::id()).is_err());
        let owner = CommandCustody::receive(&path, &nonce, std::process::id()).unwrap();
        owner.admitted(&path).unwrap();
        drop(parent);
        owner.verify().unwrap();
        assert!(path.join(".service-lasso").join(NAME).is_file());
        drop(owner);
        assert!(!path.join(".service-lasso").join(NAME).exists());
        assert!(!path.join(".service-lasso").join(RECOVERY).exists());
        assert!(crate::Workspace::open(&path).is_ok());
    }
    #[cfg(unix)]
    #[test]
    fn handed_off_wrapper_drop_does_not_touch_active_owner_namespace() {
        let (_root, path) = fixture();
        let nonce = "a".repeat(32);
        let parent = CommandCustody::create(&path, &nonce).unwrap();
        let owner = CommandCustody::receive(&path, &nonce, std::process::id()).unwrap();
        let directory = path.join(".service-lasso");
        let before = std::fs::metadata(&directory).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        drop(parent);
        owner.verify().unwrap();
        assert_eq!(
            std::fs::metadata(&directory).unwrap().modified().unwrap(),
            before,
            "previous wrapper must not create a recovery sentinel after handoff"
        );
    }
    #[cfg(unix)]
    #[test]
    fn late_previous_wrapper_leaves_successor_namespace_untouched() {
        let (_root, path) = fixture();
        let nonce = "a".repeat(32);
        let previous = CommandCustody::create(&path, &nonce).unwrap();
        let owner = CommandCustody::receive(&path, &nonce, std::process::id()).unwrap();
        drop(owner);
        let successor = CommandCustody::create(&path, &"b".repeat(32)).unwrap();
        let directory = path.join(".service-lasso");
        let before = std::fs::metadata(&directory).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        drop(previous);
        successor.verify().unwrap();
        assert_eq!(
            std::fs::metadata(&directory).unwrap().modified().unwrap(),
            before
        );
        assert!(!directory.join(RECOVERY).exists());
    }
    #[test]
    fn foreign_and_recovering_locks_are_preserved() {
        let (_root, path) = fixture();
        let root = io::root(&path).unwrap();
        let sl = io::child(&root, ".service-lasso", false).unwrap();
        let foreign = br#"{"pid":1,"nonce":"foreign","createdAt":"1970-01-01T00:00:00.000Z"}"#;
        io::write_new(&sl, NAME, foreign).unwrap();
        assert!(CommandCustody::create(&path, &"a".repeat(32)).is_err());
        assert!(CommandCustody::receive(&path, &"a".repeat(32), 1).is_err());
        assert_eq!(io::read_private(&sl, NAME).unwrap().unwrap(), foreign);
        io::remove(&sl, NAME).unwrap();
        io::write_new(&sl, RECOVERY, foreign).unwrap();
        assert!(CommandCustody::create(&path, &"a".repeat(32)).is_err());
        assert_eq!(io::read_private(&sl, RECOVERY).unwrap().unwrap(), foreign);
        assert!(io::read_private(&sl, NAME).unwrap().is_none());
    }
    #[cfg(unix)]
    #[test]
    fn replacement_is_not_removed_by_old_custodian() {
        let (_root, path) = fixture();
        let claim = CommandCustody::create(&path, &"a".repeat(32)).unwrap();
        let sl = path.join(".service-lasso");
        std::fs::rename(sl.join(NAME), sl.join("retained-old-lock")).unwrap();
        let root = io::root(&path).unwrap();
        let dir = io::child(&root, ".service-lasso", false).unwrap();
        io::write_new(&dir, NAME, b"foreign replacement").unwrap();
        drop(claim);
        assert_eq!(
            std::fs::read(sl.join(NAME)).unwrap(),
            b"foreign replacement"
        );
        assert!(sl.join("retained-old-lock").exists());
    }
}
