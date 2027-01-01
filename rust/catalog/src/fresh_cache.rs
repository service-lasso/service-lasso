//! Held-directory archive cache for explicitly initialized Linux layouts.
//! The caller must retain and revalidate its independently authorized layout.
use super::*;
use fs2::FileExt;
use std::{
    collections::BTreeSet,
    ffi::CString,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
};

mod selected_slot;
pub use selected_slot::{RecoveredOperatorSlot, SelectedOperatorSlot};

const LOCK: &str = "cache.lock";
const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    selection: String,
    size: u64,
    inventory: String,
    command: String,
}

/// A held cooperative cache lock. This type does not discover or adopt a root.
pub struct FreshOperatorCache {
    root: File,
    _lock: File,
}
fn private_file(file: &File) -> Result<()> {
    let m = file.metadata()?;
    if !m.is_file()
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o077 != 0
        || m.nlink() != 1
    {
        return Err(invalid("unsafe fresh cache file"));
    }
    Ok(())
}
fn same(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}
fn open_at(root: &File, name: &str, flags: i32, mode: u32) -> Result<File> {
    let c = CString::new(name).map_err(|_| invalid("invalid fresh cache name"))?;
    let fd = unsafe {
        libc::openat(
            root.as_raw_fd(),
            c.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            mode,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn reference(root: &File, name: &str) -> Result<File> {
    // O_PATH inspects the exact no-follow inode without opening a device or FIFO for I/O.
    let file = open_at(root, name, libc::O_PATH, 0)?;
    private_file(&file)?;
    Ok(file)
}
fn checked_name(root: &File, name: &str, file: &File) -> Result<()> {
    let named = reference(root, name)?;
    if !same(&file.metadata()?, &named.metadata()?) {
        return Err(invalid("fresh cache identity changed"));
    }
    Ok(())
}
fn existing_access(root: &File, name: &str, write: bool) -> Result<File> {
    let held = reference(root, name)?;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(write)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC);
    let file = options.open(format!("/proc/self/fd/{}", held.as_raw_fd()))?;
    private_file(&file)?;
    if !same(&held.metadata()?, &file.metadata()?) {
        return Err(invalid("fresh cache identity changed"));
    }
    checked_name(root, name, &file)?;
    Ok(file)
}
fn existing(root: &File, name: &str) -> Result<File> {
    existing_access(root, name, false)
}

fn read_bound(root: &File, name: &str, limit: u64) -> Result<Vec<u8>> {
    let mut file = existing(root, name)?;
    let before = file.metadata()?;
    if before.len() == 0 || before.len() > limit {
        return Err(invalid("fresh cache size invalid"));
    }
    let mut bytes = Vec::new();
    (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != before.len() {
        return Err(invalid("fresh cache changed"));
    }
    checked_name(root, name, &file)?;
    Ok(bytes)
}
fn create_bound(root: &File, name: &str, bytes: &[u8]) -> Result<File> {
    let mut file = open_at(
        root,
        name,
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        0o600,
    )?;
    private_file(&file)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    checked_name(root, name, &file)?;
    root.sync_all()?;
    Ok(file)
}
fn root_check(root: &File) -> Result<()> {
    let m = root.metadata()?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err(invalid("unsafe fresh cache root"));
    }
    Ok(())
}
fn slot(selection: &Selection, id: &str) -> Result<String> {
    let role = match id {
        "@cli" => "cli",
        "@tui" => "tui",
        _ => return Err(invalid("unknown client")),
    };
    Ok(format!(
        "{role}-{}",
        digest(&serde_json::to_vec(selection)?)
    ))
}
fn names(root: &File) -> Result<BTreeSet<String>> {
    let path = format!("/proc/self/fd/{}", root.as_raw_fd());
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(path)? {
        let name = entry?
            .file_name()
            .into_string()
            .map_err(|_| invalid("invalid fresh cache entry"))?;
        if !names.insert(name) || names.len() > 257 {
            return Err(invalid("invalid fresh cache inventory"));
        }
    }
    Ok(names)
}
fn validate_historical_shape(root: &File, stem: &str) -> Result<()> {
    let role = if stem.starts_with("cli-") {
        "@cli"
    } else if stem.starts_with("tui-") {
        "@tui"
    } else {
        return Err(invalid("unknown fresh cache entry"));
    };
    let raw = read_bound(root, &format!("{stem}.manifest"), MANIFEST_LIMIT)?;
    let record: Manifest = serde_json::from_slice(&raw)?;
    let selected: Selection = serde_json::from_str(&record.selection)?;
    if record.schema != 1
        || serde_json::to_string(&selected)? != record.selection
        || selected.service_id != role
        || slot(&selected, role)? != stem
    {
        return Err(invalid("malformed historical slot"));
    }
    let sha = selected
        .sha256
        .as_deref()
        .ok_or_else(|| invalid("malformed historical slot"))?;
    if pin(sha)? != sha || record.size == 0 || record.size > MAX_DOWNLOAD {
        return Err(invalid("malformed historical slot"));
    }
    let archive = reference(root, &format!("{stem}.archive"))?;
    if archive.metadata()?.len() != record.size {
        return Err(invalid("malformed historical slot"));
    }
    let inventory: BTreeMap<String, String> = serde_json::from_str(&record.inventory)?;
    if inventory.is_empty()
        || serde_json::to_string(&inventory)? != record.inventory
        || !inventory.contains_key(&record.command)
    {
        return Err(invalid("malformed historical slot"));
    }
    for (path, hash) in &inventory {
        safe_path(path)?;
        if pin(hash)? != *hash {
            return Err(invalid("malformed historical slot"));
        }
    }
    Ok(())
}
fn scan(root: &File, partial: Option<&str>) -> Result<BTreeSet<String>> {
    let all = names(root)?;
    if !all.contains(LOCK) {
        return Err(invalid("fresh cache lock missing"));
    }
    let mut stems = BTreeSet::new();
    for name in &all {
        if name == LOCK {
            continue;
        }
        let (stem, ext) = name
            .rsplit_once('.')
            .ok_or_else(|| invalid("unknown fresh cache entry"))?;
        let (role, key) = stem
            .split_once('-')
            .ok_or_else(|| invalid("unknown fresh cache entry"))?;
        if !matches!(role, "cli" | "tui")
            || key.len() != 64
            || !key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !matches!(ext, "archive" | "manifest")
        {
            return Err(invalid("unknown fresh cache entry"));
        }
        existing(root, name)?;
        stems.insert(stem.to_owned());
    }
    for stem in &stems {
        let has_archive = all.contains(&format!("{stem}.archive"));
        let has_manifest = all.contains(&format!("{stem}.manifest"));
        if !(has_archive && has_manifest
            || partial == Some(stem.as_str()) && has_archive && !has_manifest)
        {
            return Err(invalid("incomplete fresh cache slot"));
        }
        if has_archive && has_manifest {
            validate_historical_shape(root, stem)?;
        }
    }
    Ok(stems)
}
fn download_operator(
    selection: &Selection,
    get: impl Fn(&str, u64) -> Result<Vec<u8>>,
) -> Result<(Vec<u8>, u64)> {
    let mut api = reqwest::Url::parse("https://api.github.com/repos/")?;
    {
        let mut path = api
            .path_segments_mut()
            .map_err(|_| invalid("invalid API URL"))?;
        path.pop_if_empty();
        for part in selection.repo.split('/') {
            path.push(part);
        }
        path.extend(["releases", "tags", &selection.tag]);
    }
    let release: Value = serde_json::from_slice(&get(api.as_str(), 4 * 1024 * 1024)?)?;
    if release["tag_name"].as_str() != Some(&selection.tag) || release["draft"] == true {
        return Err(invalid("release identity mismatch"));
    }
    let assets = release["assets"]
        .as_array()
        .ok_or_else(|| invalid("missing release assets"))?;
    let matches: Vec<_> = assets
        .iter()
        .filter(|asset| asset["name"] == selection.asset_name)
        .collect();
    if matches.len() != 1 {
        return Err(invalid("asset unavailable or ambiguous"));
    }
    let asset = matches[0];
    let size = asset["size"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= MAX_DOWNLOAD)
        .ok_or_else(|| invalid("invalid asset size"))?;
    let url = text(asset, "browser_download_url")?;
    if selection.asset_url.as_deref() != Some(url) {
        return Err(invalid("asset URL pin mismatch"));
    }
    let expected = pin(selection
        .sha256
        .as_deref()
        .ok_or_else(|| invalid("missing catalog pin"))?)?;
    if let Some(digest) = asset["digest"].as_str() {
        let api_pin = pin(digest
            .strip_prefix("sha256:")
            .ok_or_else(|| invalid("unsupported asset digest"))?)?;
        if api_pin != expected {
            return Err(invalid("release digest conflicts with manifest pin"));
        }
    }
    if let Some(name) = &selection.checksum_asset {
        let checksums: Vec<_> = assets
            .iter()
            .filter(|asset| asset["name"] == *name)
            .collect();
        if checksums.len() != 1 {
            return Err(invalid("checksum asset unavailable or ambiguous"));
        }
        let checksum = get(text(checksums[0], "browser_download_url")?, 1024 * 1024)?;
        let text = std::str::from_utf8(&checksum)?;
        let hashes: Vec<_> = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let hash = fields.next()?;
                let file = fields.next()?.trim_start_matches('*');
                (file == selection.asset_name).then_some(hash)
            })
            .collect();
        if hashes.len() != 1 || pin(hashes[0])? != expected {
            return Err(invalid("checksum pin mismatch"));
        }
    }
    let bytes = get(url, size)?;
    if bytes.len() as u64 != size || digest(&bytes) != expected {
        return Err(invalid("archive size or checksum mismatch"));
    }
    Ok((bytes, size))
}

impl FreshOperatorCache {
    /// Install only the lock in a freshly created empty cache. No cleanup on error.
    pub fn initialize(root: File) -> Result<Self> {
        Self::initialize_inner(root, || Ok(()))
    }
    fn initialize_inner(root: File, after_create: impl FnOnce() -> Result<()>) -> Result<Self> {
        root_check(&root)?;
        if !names(&root)?.is_empty() {
            return Err(invalid("fresh cache not empty"));
        }
        let lock = create_bound(&root, LOCK, b"service-lasso.fresh-cache.v1\n")?;
        after_create()?;
        lock.try_lock_exclusive()?;
        checked_name(&root, LOCK, &lock)?;
        if read_bound(&root, LOCK, 128)? != b"service-lasso.fresh-cache.v1\n" {
            return Err(invalid("fresh cache lock invalid"));
        }
        scan(&root, None)?;
        Ok(Self { root, _lock: lock })
    }
    /// Attach only an already authorized held cache; never creates or repairs it.
    pub fn open(root: File) -> Result<Self> {
        root_check(&root)?;
        let lock = existing_access(&root, LOCK, true)?;
        lock.try_lock_exclusive()?;
        checked_name(&root, LOCK, &lock)?;
        if read_bound(&root, LOCK, 128)? != b"service-lasso.fresh-cache.v1\n" {
            return Err(invalid("fresh cache lock invalid"));
        }
        scan(&root, None)?;
        Ok(Self { root, _lock: lock })
    }
    /// Revalidate the held cooperative lock and the closed cache namespace.
    pub fn verify(&self) -> Result<()> {
        self.check_lock()?;
        scan(&self.root, None)?;
        self.check_lock()
    }
    /// Consume the held cache only after validation and an explicit unlock.
    /// An error never authorizes a subsequent launch; dropping the handle may
    /// still release its operating-system lock.
    pub fn release(self) -> Result<()> {
        self.verify()?;
        FileExt::unlock(&self._lock)?;
        Ok(())
    }
    fn check_lock(&self) -> Result<()> {
        root_check(&self.root)?;
        checked_name(&self.root, LOCK, &self._lock)?;
        if read_bound(&self.root, LOCK, 128)? != b"service-lasso.fresh-cache.v1\n" {
            return Err(invalid("fresh cache lock invalid"));
        }
        Ok(())
    }
    /// Prepare only the selected tuple; the caller revalidates held layout authority.
    pub fn prepare(
        &self,
        manifest: &Value,
        id: &str,
        offline: bool,
        check_layout: impl Fn() -> Result<()>,
    ) -> Result<VerifiedOperatorArchive> {
        check_layout()?;
        if let Some(verified) = self.read(manifest, id)? {
            check_layout()?;
            return Ok(verified);
        }
        if offline {
            return Err(invalid("verified artifact unavailable offline"));
        }
        let selected = operator::select_operator(manifest, id)?;
        let transport = transport::Transport::new()?;
        let (bytes, size) = download_operator(&selected, |url, max| {
            transport.get(url, max).map_err(|e| Box::new(e) as _)
        })?;
        check_layout()?;
        let verified = self.publish_inner(manifest, id, &bytes, size, &check_layout, |_| Ok(()))?;
        check_layout()?;
        Ok(verified)
    }
    /// Return only the currently catalog-selected tuple, independently revalidated.
    pub fn read(&self, manifest: &Value, id: &str) -> Result<Option<VerifiedOperatorArchive>> {
        self.check_lock()?;
        let selected = operator::select_operator(manifest, id)?;
        let stem = slot(&selected, id)?;
        let all = scan(&self.root, None)?;
        if !all.contains(&stem) {
            self.check_lock()?;
            return Ok(None);
        }
        let data = read_bound(&self.root, &format!("{stem}.archive"), MAX_DOWNLOAD)?;
        let raw = read_bound(&self.root, &format!("{stem}.manifest"), MANIFEST_LIMIT)?;
        let record: Manifest = serde_json::from_slice(&raw)?;
        let verified = verify_fresh_operator_archive(manifest, id, &data)?;
        let expected = Manifest {
            schema: 1,
            selection: serde_json::to_string(&selected)?,
            size: data.len() as u64,
            inventory: serde_json::to_string(verified.inventory())?,
            command: verified.command_name().to_owned(),
        };
        if record != expected {
            return Err(invalid("fresh cache manifest mismatch"));
        }
        scan(&self.root, None)?;
        self.check_lock()?;
        Ok(Some(verified))
    }
    /// Publish only while the caller revalidates its held layout at every boundary.
    pub fn publish_checked(
        &self,
        manifest: &Value,
        id: &str,
        bytes: &[u8],
        online_size: u64,
        check_layout: impl Fn() -> Result<()>,
    ) -> Result<VerifiedOperatorArchive> {
        check_layout()?;
        self.publish_inner(manifest, id, bytes, online_size, &check_layout, |_| Ok(()))
    }
    #[cfg(test)]
    fn publish(
        &self,
        manifest: &Value,
        id: &str,
        bytes: &[u8],
        online_size: u64,
    ) -> Result<VerifiedOperatorArchive> {
        self.publish_inner(manifest, id, bytes, online_size, &|| Ok(()), |_| Ok(()))
    }
    fn publish_inner(
        &self,
        manifest: &Value,
        id: &str,
        bytes: &[u8],
        online_size: u64,
        check_layout: &impl Fn() -> Result<()>,
        after_archive: impl FnOnce(&str) -> Result<()>,
    ) -> Result<VerifiedOperatorArchive> {
        self.check_lock()?;
        if bytes.len() as u64 != online_size {
            return Err(invalid("release size mismatch"));
        }
        let verified = verify_fresh_operator_archive(manifest, id, bytes)?;
        let selected = operator::select_operator(manifest, id)?;
        let stem = slot(&selected, id)?;
        let all = scan(&self.root, None)?;
        if all.contains(&stem) {
            return Err(invalid("fresh cache slot already exists"));
        }
        let record = Manifest {
            schema: 1,
            selection: serde_json::to_string(&selected)?,
            size: bytes.len() as u64,
            inventory: serde_json::to_string(verified.inventory())?,
            command: verified.command_name().to_owned(),
        };
        let record = serde_json::to_vec(&record)?;
        if record.len() as u64 > MANIFEST_LIMIT {
            return Err(invalid("fresh cache manifest too large"));
        }
        check_layout()?;
        self.check_lock()?;
        let archive_name = format!("{stem}.archive");
        let manifest_name = format!("{stem}.manifest");
        let archive = create_bound(&self.root, &archive_name, bytes)?;
        after_archive(&archive_name)?;
        check_layout()?;
        self.check_lock()?;
        scan(&self.root, Some(&stem))?;
        checked_name(&self.root, &archive_name, &archive)?;
        check_layout()?;
        let saved = create_bound(&self.root, &manifest_name, &record)?;
        check_layout()?;
        self.check_lock()?;
        checked_name(&self.root, &archive_name, &archive)?;
        checked_name(&self.root, &manifest_name, &saved)?;
        scan(&self.root, None)?;
        self.read(manifest, id)?
            .ok_or_else(|| invalid("fresh cache publication missing"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    fn fixture() -> (tempfile::TempDir, File) {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let file = File::open(dir.path()).unwrap();
        (dir, file)
    }
    fn artifact(id: &str, tag: &str, variant: u8) -> (Value, Vec<u8>) {
        let (repo, command) = if id == "@cli" {
            ("service-lasso/service-lasso-cli", "service-lassoctl")
        } else {
            ("service-lasso/service-lasso-tui", "service-lasso-tui")
        };
        let mut image = vec![0u8; 64];
        image[..4].copy_from_slice(b"\x7fELF");
        image[4] = 2;
        image[5] = 1;
        image[16] = 2;
        let machine = if Host::current().arch == "arm64" {
            183u16
        } else {
            62u16
        };
        image[18..20].copy_from_slice(&machine.to_le_bytes());
        image[32] = variant;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file(command, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(&image).unwrap();
        let bytes = w.finish().unwrap().into_inner();
        let asset = "client.zip";
        let manifest = serde_json::json!({"id":id,"role":"provider","version":tag,"artifact":{"kind":"archive","source":{"type":"github-release","repo":repo,"tag":tag},"platforms":{"default":{"assetName":asset,"assetUrl":format!("https://github.com/{repo}/releases/download/{tag}/{asset}"),"archiveType":"zip","command":command,"sha256":digest(&bytes)}}}});
        (manifest, bytes)
    }
    fn tree(path: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(path)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (
                    e.file_name().into_string().unwrap(),
                    fs::read(e.path()).unwrap(),
                )
            })
            .collect()
    }
    #[test]
    fn explicit_release_reports_contention_and_refuses_corrupt_cache() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let busy = FreshOperatorCache::open(File::open(dir.path()).unwrap())
            .err()
            .unwrap();
        assert_eq!(
            busy.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let before = tree(dir.path());
        cache.release().unwrap();
        assert_eq!(tree(dir.path()), before);
        let next = FreshOperatorCache::open(File::open(dir.path()).unwrap()).unwrap();
        next.release().unwrap();

        let (bad_dir, bad_root) = fixture();
        let bad = FreshOperatorCache::initialize(bad_root).unwrap();
        fs::write(bad_dir.path().join("unexpected"), b"generated").unwrap();
        let unchanged = tree(bad_dir.path());
        assert!(bad.release().is_err());
        assert_eq!(tree(bad_dir.path()), unchanged);
        assert!(FreshOperatorCache::open(File::open(bad_dir.path()).unwrap()).is_err());
    }
    #[test]
    fn online_metadata_binds_size_asset_and_catalog_digest() {
        let (manifest, bytes) = artifact("@cli", "v1", 1);
        let selected = operator::select_operator(&manifest, "@cli").unwrap();
        let metadata = serde_json::json!({"tag_name":selected.tag,"draft":false,"assets":[{"name":selected.asset_name,"size":bytes.len(),"browser_download_url":selected.asset_url,"digest":format!("sha256:{}", selected.sha256.as_ref().unwrap())}]});
        let fetch = |url: &str, _max: u64| -> Result<Vec<u8>> {
            if url.starts_with("https://api.github.com/") {
                Ok(serde_json::to_vec(&metadata)?)
            } else {
                Ok(bytes.clone())
            }
        };
        let (downloaded, size) = download_operator(&selected, fetch).unwrap();
        assert_eq!(downloaded, bytes);
        assert_eq!(size, bytes.len() as u64);
        let mut bad = metadata.clone();
        bad["assets"][0]["size"] = (bytes.len() as u64 + 1).into();
        assert!(
            download_operator(&selected, |url, _| {
                if url.starts_with("https://api.github.com/") {
                    Ok(serde_json::to_vec(&bad)?)
                } else {
                    Ok(bytes.clone())
                }
            })
            .is_err()
        );
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let before = tree(dir.path());
        assert!(cache.prepare(&manifest, "@cli", true, || Ok(())).is_err());
        assert_eq!(tree(dir.path()), before);
    }

    #[test]
    fn exact_selection_repin_and_old_offline_reuse_for_both_roles() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        assert!(FreshOperatorCache::open(File::open(dir.path()).unwrap()).is_err());
        for role in ["@cli", "@tui"] {
            let (old, old_bytes) = artifact(role, "v1", 1);
            let (new, new_bytes) = artifact(role, "v2", 2);
            let (missing, _) = artifact(role, "v3", 3);
            assert!(cache.read(&old, role).unwrap().is_none());
            cache
                .publish(&old, role, &old_bytes, old_bytes.len() as u64)
                .unwrap();
            let previous = tree(dir.path());
            assert!(cache.read(&new, role).unwrap().is_none());
            assert_eq!(tree(dir.path()), previous);
            cache
                .publish(&new, role, &new_bytes, new_bytes.len() as u64)
                .unwrap();
            assert_eq!(cache.read(&old, role).unwrap().unwrap().command()[32], 1);
            assert_eq!(cache.read(&new, role).unwrap().unwrap().command()[32], 2);
            assert!(cache.read(&missing, role).unwrap().is_none());
        }
    }
    #[test]
    fn corrupt_selected_unknown_and_partial_entries_refuse_unchanged() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let (m, bytes) = artifact("@cli", "v1", 1);
        cache
            .publish(&m, "@cli", &bytes, bytes.len() as u64)
            .unwrap();
        let stem = slot(&operator::select_operator(&m, "@cli").unwrap(), "@cli").unwrap();
        fs::write(dir.path().join(format!("{stem}.archive")), b"corrupt").unwrap();
        let before = tree(dir.path());
        assert!(cache.read(&m, "@cli").is_err());
        assert_eq!(tree(dir.path()), before);
        fs::write(dir.path().join("unknown"), b"keep").unwrap();
        let before = tree(dir.path());
        assert!(cache.read(&m, "@cli").is_err());
        assert_eq!(tree(dir.path()), before);
    }
    #[test]
    fn changed_layout_stops_before_manifest_publication() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let (manifest, bytes) = artifact("@cli", "v1", 1);
        let changed = std::cell::Cell::new(false);
        let result = cache.publish_inner(
            &manifest,
            "@cli",
            &bytes,
            bytes.len() as u64,
            &|| {
                if changed.get() {
                    Err(invalid("changed layout"))
                } else {
                    Ok(())
                }
            },
            |_| {
                changed.set(true);
                Ok(())
            },
        );
        assert!(result.is_err());
        let selected = operator::select_operator(&manifest, "@cli").unwrap();
        let stem = slot(&selected, "@cli").unwrap();
        assert!(dir.path().join(format!("{stem}.archive")).is_file());
        assert!(!dir.path().join(format!("{stem}.manifest")).exists());
    }

    #[test]
    fn interrupted_publication_preserves_partial_and_refuses() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let (manifest, bytes) = artifact("@cli", "v1", 1);
        assert!(
            cache
                .publish_inner(
                    &manifest,
                    "@cli",
                    &bytes,
                    bytes.len() as u64,
                    &|| Ok(()),
                    |_| Err(invalid("injected interruption"))
                )
                .is_err()
        );
        let before = tree(dir.path());
        assert!(cache.read(&manifest, "@cli").is_err());
        assert_eq!(tree(dir.path()), before);
    }
    #[test]
    fn replaced_archive_symlink_never_writes_target() {
        use std::os::unix::fs::symlink;
        let (dir, root) = fixture();
        let other = tempfile::tempdir().unwrap();
        let target = other.path().join("foreign");
        fs::write(&target, b"keep").unwrap();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let (manifest, bytes) = artifact("@cli", "v1", 1);
        let result = cache.publish_inner(
            &manifest,
            "@cli",
            &bytes,
            bytes.len() as u64,
            &|| Ok(()),
            |name| {
                fs::remove_file(dir.path().join(name))?;
                symlink(&target, dir.path().join(name))?;
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        let selected = operator::select_operator(&manifest, "@cli").unwrap();
        let stem = slot(&selected, "@cli").unwrap();
        assert!(!dir.path().join(format!("{stem}.manifest")).exists());
        assert!(
            fs::symlink_metadata(dir.path().join(format!("{stem}.archive")))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn replaced_new_lock_is_not_adopted() {
        let (dir, root) = fixture();
        let result = FreshOperatorCache::initialize_inner(root, || {
            fs::rename(dir.path().join(LOCK), dir.path().join("displaced"))?;
            fs::write(dir.path().join(LOCK), b"service-lasso.fresh-cache.v1\n")?;
            fs::set_permissions(dir.path().join(LOCK), fs::Permissions::from_mode(0o600))?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read(dir.path().join(LOCK)).unwrap(),
            b"service-lasso.fresh-cache.v1\n"
        );
        assert_eq!(
            fs::read(dir.path().join("displaced")).unwrap(),
            b"service-lasso.fresh-cache.v1\n"
        );
    }

    #[test]
    fn fifo_is_refused_without_opening_or_mutating_it() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let (manifest, bytes) = artifact("@cli", "v1", 1);
        cache
            .publish(&manifest, "@cli", &bytes, bytes.len() as u64)
            .unwrap();
        let fifo = dir.path().join(format!("tui-{}.archive", "a".repeat(64)));
        let name = CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let before = fs::symlink_metadata(&fifo).unwrap();
        assert!(cache.read(&manifest, "@cli").is_err());
        let after = fs::symlink_metadata(&fifo).unwrap();
        assert_eq!(
            (before.dev(), before.ino(), before.mode()),
            (after.dev(), after.ino(), after.mode())
        );
    }

    #[test]
    fn existing_inert_slot_is_not_interpreted_and_orphan_refuses() {
        let (dir, root) = fixture();
        let cache = FreshOperatorCache::initialize(root).unwrap();
        let (m, bytes) = artifact("@cli", "v1", 1);
        cache
            .publish(&m, "@cli", &bytes, bytes.len() as u64)
            .unwrap();
        let (historical, old_bytes) = artifact("@tui", "v1", 2);
        cache
            .publish(&historical, "@tui", &old_bytes, old_bytes.len() as u64)
            .unwrap();
        let selected = operator::select_operator(&historical, "@tui").unwrap();
        let name = slot(&selected, "@tui").unwrap();
        let archive = dir.path().join(format!("{name}.archive"));
        let mut damaged = fs::read(&archive).unwrap();
        damaged[0] ^= 1;
        fs::write(&archive, damaged).unwrap();
        let before = tree(dir.path());
        assert!(cache.read(&m, "@cli").unwrap().is_some());
        assert!(cache.read(&historical, "@tui").is_err());
        assert_eq!(tree(dir.path()), before);
        let manifest_path = dir.path().join(format!("{name}.manifest"));
        fs::write(&manifest_path, b"malformed").unwrap();
        let before = tree(dir.path());
        assert!(cache.read(&m, "@cli").is_err());
        assert_eq!(tree(dir.path()), before);
        fs::remove_file(manifest_path).unwrap();
        let before = tree(dir.path());
        assert!(cache.read(&m, "@cli").is_err());
        assert_eq!(tree(dir.path()), before);
    }
}
