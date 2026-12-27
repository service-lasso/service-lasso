//! Read-only custody of one previous-writer diagnostic observation.
use crate::{Error, Result, decode_bounded_json, io};
use cap_std::fs::{Dir, File};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const LIMIT: usize = 128 * 1024;
pub struct HealthSource {
    path: PathBuf,
    id: String,
    root: Dir,
    service: Dir,
    state: Dir,
    manifest: File,
    hash: [u8; 32],
    history: File,
    bytes: Vec<u8>,
}

fn optional<T>(item: Result<T>) -> Result<Option<T>> {
    match item {
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}
fn bounded(file: &mut File, limit: usize) -> Result<Vec<u8>> {
    if file.metadata()?.len() > limit as u64 {
        return Err(Error::Oversized);
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::Oversized);
    }
    Ok(bytes)
}
fn same_dir(a: &Dir, b: &Dir) -> Result<()> {
    if !io::same(&a.dir_metadata()?, &b.dir_metadata()?) {
        return Err(Error::UnsafePath);
    }
    Ok(())
}
fn same_file(a: &File, b: &File) -> Result<()> {
    let meta = a.metadata()?;
    if !io::regular(&meta) || !io::same(&meta, &b.metadata()?) {
        return Err(Error::UnsafePath);
    }
    Ok(())
}

impl HealthSource {
    /// Missing state is not a measurement. No directory, lease or file is created.
    pub fn capture(path: &Path, id: &str, expected: &Value) -> Result<Option<Self>> {
        let name = id.strip_prefix('@').unwrap_or(id);
        if id.len() > 128 || !io::safe_name(name) || expected["id"].as_str() != Some(id) {
            return Err(Error::UnsafePath);
        }
        let root = io::root(path)?;
        let service = io::child(&root, id, false)?;
        let Some(state) = optional(io::child(&service, ".state", false))? else {
            return Ok(None);
        };
        let Some(mut history) = optional(io::open(&state, "health.json", false))? else {
            return Ok(None);
        };
        let mut manifest = io::open(&service, "service.json", false)?;
        let data = bounded(&mut manifest, crate::MAX_BYTES)?;
        if &decode_bounded_json(&data)? != expected {
            return Err(Error::Corrupt);
        }
        let hash = Sha256::digest(&data).into();
        let bytes = bounded(&mut history, LIMIT)?;
        Ok(Some(Self {
            path: path.into(),
            id: id.into(),
            root,
            service,
            state,
            manifest,
            hash,
            history,
            bytes,
        }))
    }

    /// Reopen the fixed names and compare with both the held identities and
    /// original contents before exposing the captured bytes to the decoder.
    pub fn verified_bytes(&self) -> Result<&[u8]> {
        let mut manifest = io::open(&self.service, "service.json", false)?;
        let mut history = io::open(&self.state, "health.json", false)?;
        same_file(&self.manifest, &manifest)?;
        same_file(&self.history, &history)?;
        let hash: [u8; 32] = Sha256::digest(bounded(&mut manifest, crate::MAX_BYTES)?).into();
        if hash != self.hash || bounded(&mut history, LIMIT)? != self.bytes {
            return Err(Error::Corrupt);
        }
        same_file(&self.history, &io::open(&self.state, "health.json", false)?)?;
        same_file(
            &self.manifest,
            &io::open(&self.service, "service.json", false)?,
        )?;
        same_dir(&self.state, &io::child(&self.service, ".state", false)?)?;
        same_dir(&self.service, &io::child(&self.root, &self.id, false)?)?;
        same_dir(&self.root, &io::root(&self.path)?)?;
        Ok(&self.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn exercise(f: impl FnOnce(&Path, &Dir, &Value)) {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("catalog");
        io::create_private(&path).unwrap();
        let root = io::root(&path).unwrap();
        let svc = io::child(&root, "@demo", true).unwrap();
        let manifest = json!({"id":"@demo","name":"Demo"});
        io::write_new(&svc, "service.json", manifest.to_string().as_bytes()).unwrap();
        f(&path, &svc, &manifest);
    }
    #[test]
    fn absence_does_not_create_or_adopt_state() {
        exercise(|path, svc, m| {
            assert!(HealthSource::capture(path, "@demo", m).unwrap().is_none());
            assert!(!path.join("@demo/.state").exists());
            let state = io::child(svc, ".state", true).unwrap();
            assert!(HealthSource::capture(path, "@demo", m).unwrap().is_none());
            assert_eq!(state.entries().unwrap().count(), 0);
            assert_eq!(fs::read_dir(path).unwrap().count(), 1);
            for id in ["..", "@..", "a/b", "@", "../other"] {
                assert!(HealthSource::capture(path, id, &json!({"id":id})).is_err());
            }
        })
    }
    #[test]
    fn exact_service_and_member_only() {
        exercise(|path, svc, m| {
            let state = io::child(svc, ".state", true).unwrap();
            io::write_new(&state, "health.json", b"exact").unwrap();
            let snap = HealthSource::capture(path, "@demo", m).unwrap().unwrap();
            assert_eq!(snap.verified_bytes().unwrap(), b"exact");
            for bad in [json!({"id":"@demo"}), json!({"id":"other","name":"Demo"})] {
                assert!(HealthSource::capture(path, "@demo", &bad).is_err());
            }
        })
    }
    #[test]
    fn oversized_member_is_never_returned() {
        exercise(|path, svc, m| {
            let state = io::child(svc, ".state", true).unwrap();
            io::write_new(&state, "health.json", &vec![0; LIMIT + 1]).unwrap();
            assert!(matches!(
                HealthSource::capture(path, "@demo", m),
                Err(Error::Oversized)
            ));
        })
    }
    #[test]
    #[cfg(unix)]
    fn held_history_rejects_each_changed_component() {
        for name in [
            "",
            "@demo",
            "@demo/.state",
            "@demo/service.json",
            "@demo/.state/health.json",
        ] {
            exercise(|path, svc, m| {
                let state = io::child(svc, ".state", true).unwrap();
                io::write_new(&state, "health.json", b"prior").unwrap();
                let snap = HealthSource::capture(path, "@demo", m).unwrap().unwrap();
                let member = path.join(name);
                let old = path.with_file_name("moved");
                fs::rename(&member, &old).unwrap();
                if old.is_file() {
                    fs::copy(&old, &member).unwrap();
                } else {
                    fs::create_dir(&member).unwrap();
                }
                assert!(snap.verified_bytes().is_err());
            });
        }
    }
    #[test]
    #[cfg(unix)]
    fn rejects_same_inode_rewrites_aliases_and_redirects() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        exercise(|path, svc, m| {
            let state = io::child(svc, ".state", true).unwrap();
            io::write_new(&state, "health.json", b"prior").unwrap();
            let file = path.join("@demo/.state/health.json");
            let capture = || HealthSource::capture(path, "@demo", m);
            let snap = capture().unwrap().unwrap();
            fs::write(&file, b"other").unwrap();
            assert!(snap.verified_bytes().is_err());
            fs::write(&file, b"prior").unwrap();
            let other = path.join("other");
            fs::hard_link(&file, &other).unwrap();
            assert!(snap.verified_bytes().is_err() && capture().is_err());
            fs::remove_file(&file).unwrap();
            symlink(&other, &file).unwrap();
            assert!(snap.verified_bytes().is_err() && capture().is_err());
            fs::remove_file(&file).unwrap();
            fs::rename(&other, &file).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
            assert!(snap.verified_bytes().is_err() && capture().is_err());
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
            fs::write(path.join("@demo/service.json"), b"{}").unwrap();
            assert!(snap.verified_bytes().is_err() && capture().is_err());
        })
    }
}
