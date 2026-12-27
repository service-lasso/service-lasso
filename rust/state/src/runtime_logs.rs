//! Held previous-owner current streams. No arbitrary paths or archive enumeration.
use crate::{Error, Result, decode_bounded_json, io};
use cap_std::fs::{Dir, File};
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const FILES: [&str; 3] = ["service.log", "stdout.log", "stderr.log"];
const LIMIT: usize = 1 << 20;

struct Held {
    file: File,
    bytes: Vec<u8>,
}
impl Held {
    fn open(dir: &Dir, name: &str, limit: usize, budget: &mut usize) -> Result<Self> {
        let mut file = io::open(dir, name, false)?;
        let size = file.metadata()?.len();
        if size > limit as u64 {
            return Err(Error::Oversized);
        }
        *budget = budget.checked_sub(size as usize).ok_or(Error::Oversized)?;
        let mut bytes = Vec::new();
        (&mut file).take(size + 1).read_to_end(&mut bytes)?;
        if size != bytes.len() as u64 {
            return Err(Error::Corrupt);
        }
        Ok(Self { file, bytes })
    }
    fn matches(&self, other: &Self) -> Result<bool> {
        let meta = self.file.metadata()?;
        Ok(io::regular(&meta)
            && io::same(&meta, &other.file.metadata()?)
            && self.bytes == other.bytes)
    }
}

pub struct RuntimeLogs {
    path: PathBuf,
    id: String,
    dirs: [Dir; 4],
    manifest: Held,
    streams: [Option<Held>; 3],
}
impl RuntimeLogs {
    /// Capture a finite set of names, including absence. Refuse the entire
    /// observation if any present stream is unsafe.
    pub fn capture(path: &Path, id: &str, expected: &Value) -> Result<Self> {
        let mut budget = crate::MAX_BYTES + 3 * LIMIT;
        Self::capture_bounded(path, id, expected, &mut budget)
    }

    /// Charge bytes before reading, including rejected observations.
    pub fn capture_bounded(
        path: &Path,
        id: &str,
        expected: &Value,
        budget: &mut usize,
    ) -> Result<Self> {
        if id.len() > 128
            || !io::safe_name(id.strip_prefix('@').unwrap_or(id))
            || expected["id"].as_str() != Some(id)
        {
            return Err(Error::UnsafePath);
        }
        let root = io::root(path)?;
        let service = io::child(&root, id, false)?;
        let logs = io::child(&service, "logs", false)?;
        let runtime = io::child(&logs, "runtime", false)?;
        let manifest = Held::open(&service, "service.json", crate::MAX_BYTES, budget)?;
        if decode_bounded_json(&manifest.bytes)? != *expected {
            return Err(Error::Corrupt);
        }
        let mut streams = [None, None, None];
        for (slot, name) in streams.iter_mut().zip(FILES) {
            match Held::open(&runtime, name, LIMIT, budget) {
                Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => (),
                Ok(held) => {
                    std::str::from_utf8(&held.bytes).map_err(|_| Error::Corrupt)?;
                    *slot = Some(held);
                }
                Err(error) => return Err(error),
            }
        }
        if streams.iter().all(Option::is_none) {
            return Err(Error::Corrupt);
        }
        Ok(Self {
            path: path.into(),
            id: id.into(),
            dirs: [root, service, logs, runtime],
            manifest,
            streams,
        })
    }

    /// Return service, stdout and stderr in canonical order only after a
    /// fresh traversal verifies both manifest and source continuity.
    pub fn verified(&self) -> Result<[Option<&str>; 3]> {
        let mut budget = self.manifest.bytes.len()
            + self
                .streams
                .iter()
                .flatten()
                .map(|v| v.bytes.len())
                .sum::<usize>();
        let next = Self::capture_bounded(
            &self.path,
            &self.id,
            &decode_bounded_json(&self.manifest.bytes)?,
            &mut budget,
        )?;
        for (old, new) in self.dirs.iter().zip(&next.dirs) {
            if !io::same(&old.dir_metadata()?, &new.dir_metadata()?) {
                return Err(Error::UnsafePath);
            }
        }
        if !self.manifest.matches(&next.manifest)? {
            return Err(Error::UnsafePath);
        }
        let mut result = [None; 3];
        for ((old, new), slot) in self.streams.iter().zip(&next.streams).zip(&mut result) {
            match (old, new) {
                (None, None) => (),
                (Some(a), Some(b)) if a.matches(b)? => {
                    *slot = Some(std::str::from_utf8(&a.bytes).map_err(|_| Error::Corrupt)?);
                }
                _ => return Err(Error::UnsafePath),
            }
        }
        Ok(result)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    fn put(path: &Path, data: &[u8]) {
        fs::write(path, data).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let mut path = root.path().to_owned();
        for name in ["", "@demo", "logs", "runtime"] {
            path.push(name);
            fs::create_dir_all(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        put(
            &root.path().join("@demo/service.json"),
            br#"{"id":"@demo"}"#,
        );
        put(&path.join("service.log"), b"one\ntwo");
        (root, path)
    }
    fn capture(root: &tempfile::TempDir) -> Result<RuntimeLogs> {
        RuntimeLogs::capture(root.path(), "@demo", &json!({"id":"@demo"}))
    }
    #[test]
    fn rejects_changed_contents_presence_and_identity() {
        let (root, dir) = fixture();
        let file = dir.join("service.log");
        let held = capture(&root).unwrap();
        assert_eq!(held.verified().unwrap(), [Some("one\ntwo"), None, None]);
        let mut budget = held.manifest.bytes.len() + 6;
        assert!(
            RuntimeLogs::capture_bounded(root.path(), "@demo", &json!({"id":"@demo"}), &mut budget)
                .is_err()
        );
        assert_eq!(budget, 6);
        let stdout = dir.join("stdout.log");
        put(&stdout, b"new");
        assert!(held.verified().is_err());
        fs::remove_file(stdout).unwrap();
        put(&file, b"two\none");
        assert!(held.verified().is_err());
        fs::rename(&file, dir.join("old")).unwrap();
        put(&file, b"one\ntwo");
        assert!(held.verified().is_err());
        let held = capture(&root).unwrap();
        let manifest = root.path().join("@demo/service.json");
        fs::rename(&manifest, root.path().join("old.json")).unwrap();
        put(&manifest, br#"{"id":"@demo"}"#);
        assert!(held.verified().is_err());
        let held = capture(&root).unwrap();
        fs::rename(&dir, dir.with_file_name("prior")).unwrap();
        symlink(dir.with_file_name("prior"), &dir).unwrap();
        assert!(held.verified().is_err());
    }
    #[test]
    fn rejects_aliases_untrusted_files_and_invalid_inputs() {
        let (root, dir) = fixture();
        let f = dir.join("service.log");
        assert!(RuntimeLogs::capture(root.path(), "../@demo", &json!({"id":"../@demo"})).is_err());
        assert!(
            RuntimeLogs::capture(root.path(), "@demo", &json!({"id":"@demo","other":true}))
                .is_err()
        );
        let link = dir.join("stderr.log");
        symlink(&f, &link).unwrap();
        assert!(capture(&root).is_err());
        fs::remove_file(&link).unwrap();
        fs::hard_link(&f, &link).unwrap();
        assert!(capture(&root).is_err());
        fs::remove_file(link).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o660)).unwrap();
        assert!(capture(&root).is_err());
        put(&f, &[255]);
        assert!(capture(&root).is_err());
        put(&f, &vec![b'a'; LIMIT + 1]);
        assert!(capture(&root).is_err());
        fs::remove_file(f).unwrap();
        assert!(capture(&root).is_err());
    }
}
