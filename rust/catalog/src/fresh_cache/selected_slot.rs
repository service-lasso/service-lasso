//! Unwired admission of an existing selected slot under a caller-held namespace.
use super::*;
use crate::SelectedOperatorKey;
use ring::rand::{SecureRandom, SystemRandom};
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

fn create_directory(parent: &File, name: &str) -> Result<File> {
    let name = CString::new(name).map_err(|_| invalid("invalid selected directory name"))?;
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let name = name.to_str()?;
    directory(parent, name)
}

fn staging(namespace: &File) -> Result<(String, File)> {
    let random = SystemRandom::new();
    for _ in 0..8 {
        root_check(namespace)?;
        let mut bytes = [0u8; 16];
        random
            .fill(&mut bytes)
            .map_err(|_| invalid("stage entropy unavailable"))?;
        let mut name = String::from(".stage-");
        for byte in bytes {
            name.push_str(&format!("{byte:02x}"));
        }
        match create_directory(namespace, &name) {
            Ok(dir) => return Ok((name, dir)),
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(invalid("stage names unavailable"))
}

fn publish(namespace: &File, source: &str, target: &str) -> Result<()> {
    let source = CString::new(source).map_err(|_| invalid("invalid stage name"))?;
    let target = CString::new(target).map_err(|_| invalid("invalid selected name"))?;
    if unsafe {
        libc::renameat2(
            namespace.as_raw_fd(),
            source.as_ptr(),
            namespace.as_raw_fd(),
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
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

/// A synchronized observation, not workspace or executable authority.
pub struct RecoveredOperatorSlot {
    slot: SelectedOperatorSlot,
}

impl RecoveredOperatorSlot {
    /// Recheck the held slot. This does not launch or read an operator image.
    pub fn verify(&self) -> Result<()> {
        self.slot.verify()
    }
}

impl SelectedOperatorSlot {
    /// Synchronize a previously observed slot before any separately reviewed
    /// use. This does not establish durability of nested archive bytes.
    pub fn recover(self) -> Result<RecoveredOperatorSlot> {
        self.recover_with(|file| {
            file.sync_all()?;
            Ok(())
        })
    }

    fn recover_with(
        self,
        mut sync: impl FnMut(&File) -> Result<()>,
    ) -> Result<RecoveredOperatorSlot> {
        self.verify()?;
        for file in [
            &self.record,
            &self.cache_root,
            &self.bundle,
            &self.namespace,
        ] {
            sync(file)?;
        }
        self.verify()?;
        Ok(RecoveredOperatorSlot { slot: self })
    }
    /// Create a fresh bundle only under an already authorized held namespace.
    /// Uncertain or losing stages are retained and never automatically adopted.
    pub fn create(namespace: File, key: &SelectedOperatorKey, offline: bool) -> Result<Self> {
        Self::create_with(namespace, key, offline, || Ok(()), || Ok(()))
    }

    fn create_with(
        namespace: File,
        key: &SelectedOperatorKey,
        offline: bool,
        before_publish: impl FnOnce() -> Result<()>,
        after_publish: impl FnOnce() -> Result<()>,
    ) -> Result<Self> {
        if offline {
            return Err(invalid("selected cache unavailable offline"));
        }
        if Self::open(namespace.try_clone()?, key)?.is_some() {
            return Err(invalid("selected cache already exists"));
        }
        let (stage_name, bundle) = staging(&namespace)?;
        let _created = create_bound(&bundle, RECORD, key.record())?;
        let record = existing(&bundle, RECORD)?;
        check_record(&bundle, &record, key.record())?;
        let cache_root = create_directory(&bundle, CACHE)?;
        let cache = FreshOperatorCache::initialize(cache_root.try_clone()?)?;
        cache_root.sync_all()?;
        bundle.sync_all()?;
        namespace.sync_all()?;
        matches_directory(&namespace, &stage_name, &bundle)?;
        matches_directory(&bundle, CACHE, &cache_root)?;
        check_record(&bundle, &record, key.record())?;
        if names(&bundle)? != BTreeSet::from([CACHE.to_owned(), RECORD.to_owned()]) {
            return Err(invalid("selected bundle entries invalid"));
        }
        cache.verify()?;
        before_publish()?;
        root_check(&namespace)?;
        matches_directory(&namespace, &stage_name, &bundle)?;
        publish(&namespace, &stage_name, key.lookup())?;
        after_publish()?;
        match open_at(&namespace, &stage_name, libc::O_PATH, 0) {
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(invalid("stage name unexpectedly present")),
        }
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
        slot.bundle.sync_all()?;
        slot.namespace.sync_all()?;
        slot.verify()?;
        Ok(slot)
    }

    /// Observes only an existing selected bundle. Missing slots cause no
    /// creation; success is not recovery, use or executable authority.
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
    fn recovery_requires_successful_sync_and_unchanged_identity() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let key = key();
        let slot =
            SelectedOperatorSlot::create(File::open(dir.path()).unwrap(), &key, false).unwrap();
        drop(slot);
        let before = snapshot(dir.path());
        for failure in 0..4 {
            let observed = SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key)
                .unwrap()
                .unwrap();
            let mut calls = 0;
            let failed = observed.recover_with(|file| {
                let current = calls;
                calls += 1;
                if current == failure {
                    return Err(invalid("injected sync failure"));
                }
                file.sync_all()?;
                Ok(())
            });
            assert!(failed.is_err());
            assert_eq!(calls, failure + 1);
            assert_eq!(snapshot(dir.path()), before);
        }
        let observed = SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key)
            .unwrap()
            .unwrap();
        let recovered = observed.recover().unwrap();
        recovered.verify().unwrap();
        assert_eq!(snapshot(dir.path()), before);
        drop(recovered);

        let observed = SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key)
            .unwrap()
            .unwrap();
        let original = dir.path().join(key.lookup());
        fs::rename(&original, dir.path().join("retained-original")).unwrap();
        private_dir(&original);
        assert!(observed.recover().is_err());
    }

    #[test]
    fn offline_creation_and_existing_slot_do_not_write() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let key = key();
        let before = snapshot(dir.path());
        assert!(SelectedOperatorSlot::create(File::open(dir.path()).unwrap(), &key, true).is_err());
        assert_eq!(snapshot(dir.path()), before);
        let slot =
            SelectedOperatorSlot::create(File::open(dir.path()).unwrap(), &key, false).unwrap();
        slot.verify().unwrap();
        drop(slot);
        let existing = snapshot(dir.path());
        assert!(
            SelectedOperatorSlot::create(File::open(dir.path()).unwrap(), &key, false).is_err()
        );
        assert_eq!(snapshot(dir.path()), existing);
    }

    #[test]
    fn injected_publication_boundaries_preserve_generated_data() {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
            let key = key();
            let fail_before = || {
                if after {
                    Ok(())
                } else {
                    Err(invalid("injected before rename"))
                }
            };
            let fail_after = || {
                if after {
                    Err(invalid("injected after rename"))
                } else {
                    Ok(())
                }
            };
            let result = SelectedOperatorSlot::create_with(
                File::open(dir.path()).unwrap(),
                &key,
                false,
                fail_before,
                fail_after,
            );
            assert!(result.is_err());
            if after {
                assert_eq!(
                    fs::read(dir.path().join(key.lookup()).join(RECORD)).unwrap(),
                    key.record()
                );
                // This observes retained data only; D26 recovery has not run.
            } else {
                assert!(
                    SelectedOperatorSlot::open(File::open(dir.path()).unwrap(), &key)
                        .unwrap()
                        .is_none()
                );
                let entries = fs::read_dir(dir.path())
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(entries.len(), 1);
                assert!(entries[0].starts_with(".stage-") && entries[0].len() == 39);
                assert_eq!(
                    fs::read(dir.path().join(&entries[0]).join(RECORD)).unwrap(),
                    key.record()
                );
            }
        }
    }

    #[test]
    fn simultaneous_creators_have_one_winner() {
        use std::sync::{Arc, Barrier};
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let barrier = Arc::new(Barrier::new(3));
        let mut children = Vec::new();
        for _ in 0..2 {
            let root = File::open(dir.path()).unwrap();
            let barrier = Arc::clone(&barrier);
            children.push(std::thread::spawn(move || {
                let selection = key();
                barrier.wait();
                SelectedOperatorSlot::create(root, &selection, false)
            }));
        }
        barrier.wait();
        let first = children.remove(0).join().unwrap();
        let second = children.remove(0).join().unwrap();
        let (winner, loser) = match (first, second) {
            (Ok(winner), Err(loser)) | (Err(loser), Ok(winner)) => (winner, loser),
            _ => panic!("expected one selected-cache winner"),
        };
        assert!(
            loser.to_string() == "selected cache already exists"
                || loser
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| matches!(
                        e.kind(),
                        std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::WouldBlock
                    ))
        );
        winner.verify().unwrap();
        assert_eq!(
            fs::read(dir.path().join(key().lookup()).join(RECORD)).unwrap(),
            key().record()
        );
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
