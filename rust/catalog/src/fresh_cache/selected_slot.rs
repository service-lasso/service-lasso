//! Unwired admission of an existing selected slot under a caller-held namespace.
use super::*;
use crate::SelectedOperatorKey;
use std::os::unix::fs::FileExt as _;

const RECORD: &str = "selection";
const CACHE: &str = "cache";
const RECORD_LIMIT: u64 = 8192;

fn directory(parent: &File, name: &str) -> Result<File> {
    let dir = open_at(
        parent,
        name,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NONBLOCK,
        0,
    )?;
    root_check(&dir)?;
    if dir.metadata()?.ino() == 0 {
        return Err(invalid("selected directory identity unavailable"));
    }
    Ok(dir)
}

fn matches_directory(parent: &File, name: &str, held: &File) -> Result<()> {
    root_check(held)?;
    let named = directory(parent, name)?;
    if !same(&held.metadata()?, &named.metadata()?) {
        return Err(invalid("selected directory changed"));
    }
    Ok(())
}

fn check_record(bundle: &File, held: &File, expected: &[u8]) -> Result<()> {
    private_file(held)?;
    let before = held.metadata()?;
    if before.ino() == 0 || before.len() != expected.len() as u64 || before.len() > RECORD_LIMIT {
        return Err(invalid("selected record invalid"));
    }
    let mut bytes = vec![0; expected.len()];
    held.read_exact_at(&mut bytes, 0)?;
    let after = held.metadata()?;
    if bytes != expected
        || !same(&before, &after)
        || (
            before.len(),
            before.mtime(),
            before.mtime_nsec(),
            before.ctime(),
            before.ctime_nsec(),
        ) != (
            after.len(),
            after.mtime(),
            after.mtime_nsec(),
            after.ctime(),
            after.ctime_nsec(),
        )
    {
        return Err(invalid("selected record changed"));
    }
    checked_name(bundle, RECORD, held)
}

/// A held existing bundle and its cooperative cache lock. The caller must
/// independently establish and retain authority over the namespace ancestry.
pub struct SelectedOperatorSlot {
    namespace: File,
    bundle: File,
    record: File,
    cache_root: File,
    cache: FreshOperatorCache,
    lookup: String,
    expected: Vec<u8>,
}

impl SelectedOperatorSlot {
    /// Opens only an existing selected bundle. Missing slots cause no creation.
    pub fn open(namespace: File, key: &SelectedOperatorKey) -> Result<Option<Self>> {
        root_check(&namespace)?;
        if namespace.metadata()?.ino() == 0 || digest(key.record()) != key.lookup() {
            return Err(invalid("selected namespace or key invalid"));
        }
        let bundle = match directory(&namespace, key.lookup()) {
            Ok(bundle) => bundle,
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        if names(&bundle)? != BTreeSet::from([CACHE.to_owned(), RECORD.to_owned()]) {
            return Err(invalid("selected bundle entries invalid"));
        }
        matches_directory(&namespace, key.lookup(), &bundle)?;
        let record = existing(&bundle, RECORD)?;
        check_record(&bundle, &record, key.record())?;
        let cache_root = directory(&bundle, CACHE)?;
        matches_directory(&bundle, CACHE, &cache_root)?;
        let cache = FreshOperatorCache::open(cache_root.try_clone()?)?;
        let slot = Self {
            namespace,
            bundle,
            record,
            cache_root,
            cache,
            lookup: key.lookup().to_owned(),
            expected: key.record().to_vec(),
        };
        slot.verify()?;
        Ok(Some(slot))
    }

    /// Revalidate held objects and the exact record while the lock is held.
    pub fn verify(&self) -> Result<()> {
        root_check(&self.namespace)?;
        matches_directory(&self.namespace, &self.lookup, &self.bundle)?;
        if names(&self.bundle)? != BTreeSet::from([CACHE.to_owned(), RECORD.to_owned()]) {
            return Err(invalid("selected bundle entries changed"));
        }
        check_record(&self.bundle, &self.record, &self.expected)?;
        matches_directory(&self.bundle, CACHE, &self.cache_root)?;
        self.cache.verify()?;
        matches_directory(&self.namespace, &self.lookup, &self.bundle)?;
        check_record(&self.bundle, &self.record, &self.expected)?;
        matches_directory(&self.bundle, CACHE, &self.cache_root)?;
        if names(&self.bundle)? != BTreeSet::from([CACHE.to_owned(), RECORD.to_owned()]) {
            return Err(invalid("selected bundle entries changed"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selected_operator_key;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn key() -> SelectedOperatorKey {
        let repo = "service-lasso/service-lasso-cli";
        let manifest = serde_json::json!({"id":"@cli","role":"provider","version":"v1","artifact":{"kind":"archive","source":{"type":"github-release","repo":repo,"tag":"v1"},"platforms":{"default":{"assetName":"client.zip","assetUrl":format!("https://github.com/{repo}/releases/download/v1/client.zip"),"archiveType":"zip","command":"service-lassoctl","sha256":"0".repeat(64)}}}});
        selected_operator_key(&manifest, "@cli").unwrap()
    }
    fn private_dir(path: &Path) {
        fs::create_dir(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fn bundle(root: &Path, key: &SelectedOperatorKey, bytes: &[u8]) -> PathBuf {
        let path = root.join(key.lookup());
        private_dir(&path);
        fs::write(path.join(RECORD), bytes).unwrap();
        fs::set_permissions(path.join(RECORD), fs::Permissions::from_mode(0o600)).unwrap();
        let cache = path.join(CACHE);
        private_dir(&cache);
        FreshOperatorCache::initialize(File::open(cache).unwrap())
            .unwrap()
            .release()
            .unwrap();
        path
    }
    #[derive(Debug, PartialEq, Eq)]
    struct Row {
        id: (u64, u64),
        owner: (u32, u32),
        mode: u32,
        links: u64,
        content: Vec<u8>,
        modified: (i64, i64),
        changed: (i64, i64),
    }
    fn snapshot(path: &Path) -> BTreeMap<PathBuf, Row> {
        fn walk(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Row>) {
            let meta = fs::symlink_metadata(path).unwrap();
            let content = if meta.file_type().is_symlink() {
                fs::read_link(path)
                    .unwrap()
                    .as_os_str()
                    .as_encoded_bytes()
                    .to_vec()
            } else if meta.is_file() {
                fs::read(path).unwrap()
            } else {
                Vec::new()
            };
            out.insert(
                path.strip_prefix(root).unwrap().to_path_buf(),
                Row {
                    id: (meta.dev(), meta.ino()),
                    owner: (meta.uid(), meta.gid()),
                    mode: meta.mode(),
                    links: meta.nlink(),
                    content,
                    modified: (meta.mtime(), meta.mtime_nsec()),
                    changed: (meta.ctime(), meta.ctime_nsec()),
                },
            );
            if meta.is_dir() && !meta.file_type().is_symlink() {
                for entry in fs::read_dir(path).unwrap() {
                    walk(root, &entry.unwrap().path(), out);
                }
            }
        }
        let mut result = BTreeMap::new();
        walk(path, path, &mut result);
        result
    }

    #[test]
    fn absent_slot_does_not_write() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let before = snapshot(dir.path());
        assert!(
            SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key())
                .unwrap()
                .is_none()
        );
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn valid_slot_is_held_and_replacement_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let key = key();
        let path = bundle(dir.path(), &key, key.record());
        let before = snapshot(dir.path());
        let slot = SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key)
            .unwrap()
            .unwrap();
        slot.verify().unwrap();
        let busy = SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key)
            .err()
            .unwrap();
        assert_eq!(
            busy.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(snapshot(dir.path()), before);
        fs::rename(&path, dir.path().join("retained-original")).unwrap();
        private_dir(&path);
        assert!(slot.verify().is_err());
    }

    #[test]
    fn mismatched_partial_extra_and_redirected_bundles_refuse_unchanged() {
        for case in ["collision", "partial", "extra", "redirect"] {
            let dir = tempfile::tempdir().unwrap();
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
            let key = key();
            let path = if case == "partial" {
                let path = dir.path().join(key.lookup());
                private_dir(&path);
                path
            } else {
                bundle(
                    dir.path(),
                    &key,
                    if case == "collision" {
                        b"different-generated-record"
                    } else {
                        key.record()
                    },
                )
            };
            if case == "extra" {
                fs::write(path.join("unexpected"), b"generated").unwrap();
            }
            if case == "redirect" {
                fs::remove_file(path.join(RECORD)).unwrap();
                symlink("missing", path.join(RECORD)).unwrap();
            }
            let before = snapshot(dir.path());
            assert!(
                SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key).is_err(),
                "{case}"
            );
            assert_eq!(snapshot(dir.path()), before, "{case}");
        }
    }
}
