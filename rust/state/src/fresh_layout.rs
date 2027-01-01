//! Fresh-layout primitives. Not yet connected to workspace discovery or launch.
use crate::{Error, Result, io};
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::{
    ffi::{CString, OsStr},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{FileExt as UnixFileExt, MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
};

fn traverse_if_present(path: &Path) -> Result<Option<Dir>> {
    use cap_std::ambient_authority;
    use std::path::Component;
    if !path.is_absolute() {
        return Err(Error::UnsafePath);
    }
    let mut dir = Dir::open_ambient_dir("/", ambient_authority())?;
    for component in path.components() {
        match component {
            Component::RootDir => (),
            Component::Normal(name) => match dir.open_dir_nofollow(name) {
                Ok(next) => dir = next,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(_) => return Err(Error::UnsafePath),
            },
            _ => return Err(Error::UnsafePath),
        }
    }
    Ok(Some(dir))
}

// Hold each no-follow directory in the path, retaining any existing prefix.
fn directory_chain(path: &Path) -> Result<(Vec<Dir>, bool)> {
    use cap_std::ambient_authority;
    use std::path::Component;
    if !path.is_absolute() {
        return Err(Error::UnsafePath);
    }
    let mut dirs = vec![Dir::open_ambient_dir("/", ambient_authority())?];
    for component in path.components() {
        match component {
            Component::RootDir => (),
            Component::Normal(name) => match dirs.last().unwrap().open_dir_nofollow(name) {
                Ok(dir) => dirs.push(dir),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((dirs, false)),
                Err(_) => return Err(Error::UnsafePath),
            },
            _ => return Err(Error::UnsafePath),
        }
    }
    Ok((dirs, true))
}
const MOUNTINFO_LIMIT: u64 = 8 * 1024 * 1024;
fn decode_mount_bytes(raw: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'\\' {
            bytes.push(raw[i]);
            i += 1;
            continue;
        }
        if i + 3 >= raw.len() {
            return Err(Error::UnsafePath);
        }
        let escaped = &raw[i + 1..i + 4];
        let value = match escaped {
            b"040" => b' ',
            b"011" => b'\t',
            b"012" => b'\n',
            b"134" => b'\\',
            _ => return Err(Error::UnsafePath),
        };
        bytes.push(value);
        i += 4;
    }
    Ok(bytes)
}
fn decode_mount_path(raw: &[u8]) -> Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let path = PathBuf::from(std::ffi::OsString::from_vec(decode_mount_bytes(raw)?));
    if !path.is_absolute() {
        return Err(Error::UnsafePath);
    }
    Ok(path)
}
fn inspect_mountinfo(raw: &[u8], catalog: &Path) -> Result<()> {
    if raw.last() != Some(&b'\n') {
        return Err(Error::UnsafePath);
    }
    let mut relevant = std::collections::BTreeSet::new();
    let mut covered = false;
    let mut count = 0usize;
    for line in raw[..raw.len() - 1].split(|b| *b == b'\n') {
        if line.is_empty() {
            return Err(Error::UnsafePath);
        }
        count += 1;
        if count > 65536 {
            return Err(Error::Oversized);
        }
        let fields: Vec<_> = line
            .split(|b| *b == b' ')
            .filter(|f| !f.is_empty())
            .collect();
        let separator = fields
            .iter()
            .position(|f| *f == b"-")
            .ok_or(Error::UnsafePath)?;
        if fields.len() < 10
            || separator < 6
            || separator + 3 >= fields.len()
            || std::str::from_utf8(fields[0])
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .is_none()
            || std::str::from_utf8(fields[1])
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .is_none()
        {
            return Err(Error::UnsafePath);
        }
        let device = std::str::from_utf8(fields[2]).map_err(|_| Error::UnsafePath)?;
        let (major, minor) = device.split_once(':').ok_or(Error::UnsafePath)?;
        if major.parse::<u64>().is_err() || minor.parse::<u64>().is_err() {
            return Err(Error::UnsafePath);
        }
        decode_mount_bytes(fields[3])?;
        let path = decode_mount_path(fields[4])?;
        if catalog.starts_with(&path) {
            covered = true;
        }
        if path == catalog || path.starts_with(catalog) {
            if !relevant.insert(path.clone()) || path != catalog {
                return Err(Error::UnsafePath);
            }
        }
    }
    if count == 0 || !covered {
        return Err(Error::UnsafePath);
    }
    Ok(())
}
fn check_catalog_mounts(services: &Path, chain: &[Dir]) -> Result<()> {
    let held = chain
        .last()
        .ok_or(Error::UnsafePath)?
        .try_clone()?
        .into_std_file();
    let named = std::fs::read_link(format!("/proc/self/fd/{}", held.as_raw_fd()))?;
    if !named.is_absolute() || named.as_os_str().as_bytes().ends_with(b" (deleted)") {
        return Err(Error::UnsafePath);
    }
    let namespace = std::fs::File::open("/proc/thread-self/ns/mnt")?.metadata()?;
    let mut raw = Vec::new();
    std::fs::File::open("/proc/thread-self/mountinfo")?
        .take(MOUNTINFO_LIMIT + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > MOUNTINFO_LIMIT {
        return Err(Error::Oversized);
    }
    inspect_mountinfo(&raw, &named)?;
    let after_ns = std::fs::File::open("/proc/thread-self/ns/mnt")?.metadata()?;
    if (namespace.dev(), namespace.ino()) != (after_ns.dev(), after_ns.ino()) {
        return Err(Error::UnsafePath);
    }
    let (after, complete) = directory_chain(services)?;
    if !complete || chain.len() != after.len() {
        return Err(Error::UnsafePath);
    }
    for (a, b) in chain.iter().zip(after.iter()) {
        if !io::same(&a.dir_metadata()?, &b.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
    }
    Ok(())
}

fn catalog_disjoint(parent_path: &Path, cache: Option<&Dir>, services: &Path) -> Result<()> {
    let (catalog_chain, complete) = directory_chain(services)?;
    if let Some(cache) = cache {
        let cache_meta = cache.dir_metadata()?;
        for dir in &catalog_chain {
            if io::same(&cache_meta, &dir.dir_metadata()?) {
                return Err(Error::UnsafePath);
            }
        }
    }
    if complete {
        check_catalog_mounts(services, &catalog_chain)?;
        let catalog_meta = catalog_chain.last().unwrap().dir_metadata()?;
        let (parent_chain, parent_complete) = directory_chain(parent_path)?;
        if !parent_complete {
            return Err(Error::UnsafePath);
        }
        for dir in &parent_chain {
            if io::same(&catalog_meta, &dir.dir_metadata()?) {
                return Err(Error::UnsafePath);
            }
        }
    }
    Ok(())
}
/// Preflight a selected catalog before creating any fresh-layout object.
pub fn fresh_catalog_preflight(workspace: &Path, services: &Path) -> Result<()> {
    catalog_disjoint(workspace.parent().ok_or(Error::UnsafePath)?, None, services)
}
/// Check a held cache directory against the selected catalog before publication.
pub fn fresh_catalog_cache(workspace: &Path, cache: &std::fs::File, services: &Path) -> Result<()> {
    let dir = Dir::from_std_file(cache.try_clone()?);
    catalog_disjoint(
        workspace.parent().ok_or(Error::UnsafePath)?,
        Some(&dir),
        services,
    )
}

// Parent identity and the selected name are held across the complete invocation.
struct ParentAuthority {
    path: PathBuf,
    dir: Dir,
    name: String,
}
impl ParentAuthority {
    fn open(workspace: &Path) -> Result<Self> {
        if !workspace.is_absolute() {
            return Err(Error::UnsafePath);
        }
        let name = workspace
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or(Error::UnsafePath)?;
        if name.is_empty()
            || name.len() > 80
            || !name
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || v == b'-' || v == b'_')
        {
            return Err(Error::UnsafePath);
        }
        let path = workspace.parent().ok_or(Error::UnsafePath)?.to_path_buf();
        let dir = io::root(&path)?;
        io::private_owner(&dir.try_clone()?.into_std_file())?;
        let parent = Self {
            path,
            dir,
            name: name.to_owned(),
        };
        parent.verify()?;
        Ok(parent)
    }
    fn open_discovery(workspace: &Path) -> Result<Option<Self>> {
        if !workspace.is_absolute() {
            return Err(Error::UnsafePath);
        }
        let name = workspace
            .file_name()
            .ok_or(Error::UnsafePath)?
            .to_str()
            .unwrap_or("")
            .to_owned();
        let path = workspace.parent().ok_or(Error::UnsafePath)?.to_path_buf();
        let Some(dir) = traverse_if_present(&path)? else {
            return Ok(None);
        };
        let parent = Self { path, dir, name };
        parent.verify_visible()?;
        Ok(Some(parent))
    }
    fn verify_visible(&self) -> Result<()> {
        let named = io::traverse(&self.path)?;
        if !io::same(&self.dir.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
    fn verify(&self) -> Result<()> {
        let named = io::root(&self.path)?;
        io::private_owner(&named.try_clone()?.into_std_file())?;
        if !io::same(&self.dir.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
    fn intent_name(&self) -> Result<String> {
        let mut hash = Sha256::new();
        hash.update(b"service-lasso.fresh-layout.intent.v1\0");
        io::hash_identity(&mut hash, &self.dir.dir_metadata()?);
        hash.update((self.name.len() as u64).to_le_bytes());
        hash.update(self.name.as_bytes());
        Ok(format!(".lasso-intent-{:x}", hash.finalize()))
    }
}

// Start only an absent selected workspace; retain the parent and exclusive intent.
fn begin(workspace: &Path) -> Result<(ParentAuthority, InitLock)> {
    let parent = ParentAuthority::open(workspace)?;
    let intent = parent.intent_name()?;
    parent.verify()?;
    for name in [parent.name.as_str(), intent.as_str()] {
        match parent.dir.symlink_metadata(name) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(Error::UnsafePath),
        }
    }
    parent.verify()?;
    let lock = InitLock::create(&parent.dir, &intent)?;
    parent.verify()?;
    lock.verify(&parent.dir, &intent)?;
    Ok((parent, lock))
}

fn create_root(parent: &ParentAuthority, lock: &InitLock) -> Result<Dir> {
    let intent = parent.intent_name()?;
    parent.verify()?;
    lock.verify(&parent.dir, &intent)?;
    match parent.dir.symlink_metadata(&parent.name) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(Error::UnsafePath),
    }
    parent.verify()?;
    lock.verify(&parent.dir, &intent)?;
    let root = new_private_directory(&parent.dir, parent.name.as_ref())?;
    parent.verify()?;
    lock.verify(&parent.dir, &intent)?;
    let named = parent
        .dir
        .open_dir_nofollow(&parent.name)
        .map_err(|_| Error::UnsafePath)?;
    if !io::same(&root.dir_metadata()?, &named.dir_metadata()?) {
        return Err(Error::UnsafePath);
    }
    Ok(root)
}

struct PhysicalNames {
    binding: String,
    sentinel: String,
    cache: String,
}
fn physical_names(parent: &ParentAuthority, root: &Dir) -> Result<PhysicalNames> {
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.fresh-layout.physical.v1\0");
    io::hash_identity(&mut hash, &parent.dir.dir_metadata()?);
    io::hash_identity(&mut hash, &root.dir_metadata()?);
    let key = format!("{:x}", hash.finalize());
    Ok(PhysicalNames {
        binding: format!(".lasso-binding-{key}"),
        sentinel: format!(".lasso-sentinel-{key}"),
        cache: format!(".lasso-cache-{key}"),
    })
}

struct Sidecars {
    binding: Dir,
    sentinel: Dir,
    cache: Dir,
}
fn prepare_sidecars(
    parent: &ParentAuthority,
    lock: &InitLock,
    root: &Dir,
    service: &Dir,
    state: &Dir,
    marker: &Marker,
) -> Result<Sidecars> {
    prepare_sidecars_inner(parent, lock, root, service, state, marker, || Ok(()))
}
fn prepare_sidecars_inner(
    parent: &ParentAuthority,
    lock: &InitLock,
    root: &Dir,
    service: &Dir,
    state: &Dir,
    marker: &Marker,
    after_cache: impl FnOnce() -> Result<()>,
) -> Result<Sidecars> {
    check_state(parent, lock, root, service, state)?;
    marker.verify(state)?;
    let names = physical_names(parent, root)?;
    for name in [&names.binding, &names.sentinel, &names.cache] {
        match parent.dir.symlink_metadata(name) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(Error::UnsafePath),
        }
    }
    match root.symlink_metadata(".service-lasso-operators") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(Error::UnsafePath),
    }
    let create = |name: &str| -> Result<Dir> {
        check_state(parent, lock, root, service, state)?;
        marker.verify(state)?;
        match root.symlink_metadata(".service-lasso-operators") {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(Error::UnsafePath),
        }
        let dir = new_private_directory(&parent.dir, OsStr::new(name))?;
        check_state(parent, lock, root, service, state)?;
        marker.verify(state)?;
        let named = parent
            .dir
            .open_dir_nofollow(name)
            .map_err(|_| Error::UnsafePath)?;
        if !io::same(&dir.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        Ok(dir)
    };
    let verify_named = |name: &str, held: &Dir| -> Result<()> {
        let named = parent
            .dir
            .open_dir_nofollow(name)
            .map_err(|_| Error::UnsafePath)?;
        if !io::same(&held.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        io::private_owner(&held.try_clone()?.into_std_file())?;
        if held.entries()?.next().transpose()?.is_some() {
            return Err(Error::UnsafePath);
        }
        Ok(())
    };
    let cache = create(&names.cache)?;
    after_cache()?;
    verify_named(&names.cache, &cache)?;
    let binding = create(&names.binding)?;
    verify_named(&names.cache, &cache)?;
    verify_named(&names.binding, &binding)?;
    let sentinel = create(&names.sentinel)?;
    verify_named(&names.cache, &cache)?;
    verify_named(&names.binding, &binding)?;
    verify_named(&names.sentinel, &sentinel)?;
    match root.symlink_metadata(".service-lasso-operators") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(Error::UnsafePath),
    }
    Ok(Sidecars {
        binding,
        sentinel,
        cache,
    })
}

fn check_root(parent: &ParentAuthority, lock: &InitLock, root: &Dir) -> Result<()> {
    parent.verify()?;
    lock.verify(&parent.dir, &parent.intent_name()?)?;
    let named = parent
        .dir
        .open_dir_nofollow(&parent.name)
        .map_err(|_| Error::UnsafePath)?;
    if !io::same(&root.dir_metadata()?, &named.dir_metadata()?) {
        return Err(Error::UnsafePath);
    }
    io::private_owner(&root.try_clone()?.into_std_file())?;
    Ok(())
}
fn create_state(parent: &ParentAuthority, lock: &InitLock, root: &Dir) -> Result<(Dir, Dir)> {
    check_root(parent, lock, root)?;
    let service = new_private_directory(root, OsStr::new(".service-lasso"))?;
    check_root(parent, lock, root)?;
    let named_service = root
        .open_dir_nofollow(".service-lasso")
        .map_err(|_| Error::UnsafePath)?;
    if !io::same(&service.dir_metadata()?, &named_service.dir_metadata()?) {
        return Err(Error::UnsafePath);
    }
    let state = new_private_directory(&service, OsStr::new("native-state"))?;
    check_root(parent, lock, root)?;
    let named_service = root
        .open_dir_nofollow(".service-lasso")
        .map_err(|_| Error::UnsafePath)?;
    let named_state = named_service
        .open_dir_nofollow("native-state")
        .map_err(|_| Error::UnsafePath)?;
    if !io::same(&service.dir_metadata()?, &named_service.dir_metadata()?)
        || !io::same(&state.dir_metadata()?, &named_state.dir_metadata()?)
    {
        return Err(Error::UnsafePath);
    }
    Ok((service, state))
}

fn check_state(
    parent: &ParentAuthority,
    lock: &InitLock,
    root: &Dir,
    service: &Dir,
    state: &Dir,
) -> Result<()> {
    check_root(parent, lock, root)?;
    let named_service = root
        .open_dir_nofollow(".service-lasso")
        .map_err(|_| Error::UnsafePath)?;
    let named_state = named_service
        .open_dir_nofollow("native-state")
        .map_err(|_| Error::UnsafePath)?;
    if !io::same(&service.dir_metadata()?, &named_service.dir_metadata()?)
        || !io::same(&state.dir_metadata()?, &named_state.dir_metadata()?)
    {
        return Err(Error::UnsafePath);
    }
    io::private_owner(&service.try_clone()?.into_std_file())?;
    io::private_owner(&state.try_clone()?.into_std_file())?;
    Ok(())
}
const MARKER: &str = "fresh-operator-v1.json";
struct Marker {
    file: std::fs::File,
    bytes: Vec<u8>,
}
impl Marker {
    fn open(state: &Dir) -> Result<Self> {
        let mut file = existing_file(state, MARKER, false)?;
        let size = file.metadata()?.len();
        if size == 0 || size > 128 {
            return Err(Error::Corrupt);
        }
        let mut bytes = Vec::new();
        (&mut file).take(129).read_to_end(&mut bytes)?;
        let nonce: String = serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt)?;
        if nonce.len() != 64
            || !nonce
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || serde_json::to_vec(&nonce).map_err(|_| Error::Corrupt)? != bytes
        {
            return Err(Error::Corrupt);
        }
        let marker = Self { file, bytes };
        marker.verify(state)?;
        Ok(marker)
    }
    fn create(
        parent: &ParentAuthority,
        lock: &InitLock,
        root: &Dir,
        service: &Dir,
        state: &Dir,
    ) -> Result<Self> {
        check_state(parent, lock, root, service, state)?;
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(|_| Error::Corrupt)?;
        let text = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let bytes = serde_json::to_vec(&text).map_err(|_| Error::Corrupt)?;
        let mut file = io::new_file(state, MARKER)?.into_std();
        file.write_all(&bytes)?;
        file.sync_all()?;
        io::sync_dir(state)?;
        let marker = Self { file, bytes };
        check_state(parent, lock, root, service, state)?;
        marker.verify(state)?;
        Ok(marker)
    }
    fn verify(&self, state: &Dir) -> Result<()> {
        io::private_owner(&self.file)?;
        let m = self.file.metadata()?;
        if !m.is_file() || m.nlink() != 1 || m.len() != self.bytes.len() as u64 {
            return Err(Error::UnsafePath);
        }
        let mut bytes = vec![0; self.bytes.len()];
        if self.file.read_at(&mut bytes, 0)? != bytes.len() || bytes != self.bytes {
            return Err(Error::UnsafePath);
        }
        let held = cap_std::fs::File::from_std(self.file.try_clone()?).metadata()?;
        if !io::same(&held, &state.symlink_metadata(MARKER)?) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Binding {
    schema: u8,
    selected_name: String,
    parent: String,
    root: String,
    cache: String,
    binding: String,
    sentinel: String,
    marker: String,
    marker_created: Option<String>,
    nonce: String,
}
fn physical_id(meta: &cap_std::fs::Metadata) -> String {
    let mut hash = Sha256::new();
    hash.update(b"service-lasso.fresh-layout.object.v1\0");
    io::hash_identity(&mut hash, meta);
    format!("{:x}", hash.finalize())
}
fn binding_value(
    parent: &ParentAuthority,
    root: &Dir,
    sidecars: &Sidecars,
    marker: &Marker,
) -> Result<Binding> {
    let marker_meta = cap_std::fs::File::from_std(marker.file.try_clone()?).metadata()?;
    let nonce: String = serde_json::from_slice(&marker.bytes).map_err(|_| Error::Corrupt)?;
    let marker_created = match marker.file.metadata()?.created() {
        Ok(time) => {
            let (sign, duration) = match time.duration_since(std::time::UNIX_EPOCH) {
                Ok(duration) => ("+", duration),
                Err(error) => ("-", error.duration()),
            };
            Some(format!(
                "{sign}{}:{:09}",
                duration.as_secs(),
                duration.subsec_nanos()
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::Unsupported => None,
        Err(error) => return Err(error.into()),
    };
    Ok(Binding {
        schema: 1,
        selected_name: parent.name.clone(),
        parent: physical_id(&parent.dir.dir_metadata()?),
        root: physical_id(&root.dir_metadata()?),
        cache: physical_id(&sidecars.cache.dir_metadata()?),
        binding: physical_id(&sidecars.binding.dir_metadata()?),
        sentinel: physical_id(&sidecars.sentinel.dir_metadata()?),
        marker: physical_id(&marker_meta),
        marker_created,
        nonce,
    })
}

struct PublishedRecords {
    binding: RecordFile,
    sentinel: RecordFile,
}
fn check_sidecars(
    parent: &ParentAuthority,
    lock: &InitLock,
    root: &Dir,
    service: &Dir,
    state: &Dir,
    marker: &Marker,
    sidecars: &Sidecars,
) -> Result<()> {
    check_state(parent, lock, root, service, state)?;
    marker.verify(state)?;
    match root.symlink_metadata(".service-lasso-operators") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        _ => return Err(Error::UnsafePath),
    }
    let names = physical_names(parent, root)?;
    for (name, held) in [
        (&names.cache, &sidecars.cache),
        (&names.binding, &sidecars.binding),
        (&names.sentinel, &sidecars.sentinel),
    ] {
        let named = parent
            .dir
            .open_dir_nofollow(name)
            .map_err(|_| Error::UnsafePath)?;
        if !io::same(&held.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        io::private_owner(&held.try_clone()?.into_std_file())?;
    }
    Ok(())
}
fn publish_records(
    parent: &ParentAuthority,
    lock: &InitLock,
    root: &Dir,
    service: &Dir,
    state: &Dir,
    marker: &Marker,
    sidecars: &Sidecars,
    check_cache: impl Fn() -> Result<()>,
    after_first: impl FnOnce() -> Result<()>,
) -> Result<PublishedRecords> {
    let check = || -> Result<()> {
        check_sidecars(parent, lock, root, service, state, marker, sidecars)?;
        check_cache()
    };
    check()?;
    if sidecars.binding.entries()?.next().transpose()?.is_some()
        || sidecars.sentinel.entries()?.next().transpose()?.is_some()
    {
        return Err(Error::UnsafePath);
    }
    let value = binding_value(parent, root, sidecars, marker)?;
    let bytes = serde_json::to_vec(&value).map_err(|_| Error::Corrupt)?;
    let binding = RecordFile::create(&sidecars.binding, &bytes)?;
    after_first()?;
    check()?;
    binding.verify(&sidecars.binding)?;
    if binding_value(parent, root, sidecars, marker)? != value {
        return Err(Error::UnsafePath);
    }
    let sentinel = RecordFile::create(&sidecars.sentinel, &bytes)?;
    check()?;
    binding.verify(&sidecars.binding)?;
    sentinel.verify(&sidecars.sentinel)?;
    if binding_value(parent, root, sidecars, marker)? != value {
        return Err(Error::UnsafePath);
    }
    Ok(PublishedRecords { binding, sentinel })
}

// Admit existing regular files without opening a substituted FIFO or device for I/O.
fn existing_file(dir: &Dir, name: &str, write: bool) -> Result<std::fs::File> {
    if !io::safe_name(name) {
        return Err(Error::UnsafePath);
    }
    let path = CString::new(name).map_err(|_| Error::UnsafePath)?;
    let base = dir.try_clone()?.into_std_file();
    let fd = unsafe {
        libc::openat(
            base.as_raw_fd(),
            path.as_ptr(),
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let held = unsafe { std::fs::File::from_raw_fd(fd) };
    io::private_owner(&held)?;
    let m = held.metadata()?;
    if !m.is_file() || m.nlink() != 1 {
        return Err(Error::UnsafePath);
    }
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(format!("/proc/self/fd/{}", held.as_raw_fd()))?;
    io::private_owner(&opened)?;
    let other = opened.metadata()?;
    if (m.dev(), m.ino()) != (other.dev(), other.ino()) {
        return Err(Error::UnsafePath);
    }
    let opened_meta = cap_std::fs::File::from_std(opened.try_clone()?).metadata()?;
    if !io::same(&opened_meta, &dir.symlink_metadata(name)?) {
        return Err(Error::UnsafePath);
    }
    Ok(opened)
}
fn load_record(dir: &Dir) -> Result<RecordFile> {
    let mut file = existing_file(dir, "binding.json", false)?;
    let m = file.metadata()?;
    if m.len() == 0 || m.len() > crate::MAX_BYTES as u64 {
        return Err(Error::Oversized);
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(crate::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != m.len() {
        return Err(Error::UnsafePath);
    }
    let record = RecordFile { file, bytes };
    record.verify(dir)?;
    Ok(record)
}

pub struct FreshLayout {
    parent: ParentAuthority,
    lock: InitLock,
    root: Dir,
    service: Dir,
    state: Dir,
    marker: Marker,
    sidecars: Sidecars,
    records: PublishedRecords,
}
fn readable_directory(dir: &Dir) -> Result<std::fs::File> {
    let held = dir.try_clone()?.into_std_file();
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(format!("/proc/self/fd/{}", held.as_raw_fd()))?;
    let a = held.metadata()?;
    let b = opened.metadata()?;
    if !b.is_dir() || (a.dev(), a.ino()) != (b.dev(), b.ino()) {
        return Err(Error::UnsafePath);
    }
    io::private_owner(&opened)?;
    Ok(opened)
}
fn check_prospective_catalog(parent: &ParentAuthority, root: &Dir, services: &Path) -> Result<()> {
    let names = physical_names(parent, root)?;
    let prospective = parent.path.join(names.cache);
    if services.starts_with(&prospective) {
        return Err(Error::UnsafePath);
    }
    catalog_disjoint(&parent.path, None, services)
}
pub fn initialize<T>(
    workspace: &Path,
    services: &Path,
    prepare_cache: impl FnOnce(std::fs::File) -> Result<T>,
    verify_cache: impl Fn(&T) -> Result<()>,
) -> Result<(FreshLayout, T)> {
    fresh_catalog_preflight(workspace, services)?;
    let (parent, lock) = begin(workspace)?;
    let root = create_root(&parent, &lock)?;
    check_root(&parent, &lock, &root)?;
    check_prospective_catalog(&parent, &root, services)?;
    let (service, state) = create_state(&parent, &lock, &root)?;
    let marker = Marker::create(&parent, &lock, &root, &service, &state)?;
    let sidecars = prepare_sidecars(&parent, &lock, &root, &service, &state, &marker)?;
    check_sidecars(&parent, &lock, &root, &service, &state, &marker, &sidecars)?;
    if sidecars.cache.entries()?.next().transpose()?.is_some() {
        return Err(Error::UnsafePath);
    }
    let cache = prepare_cache(readable_directory(&sidecars.cache)?)?;
    let records = publish_records(
        &parent,
        &lock,
        &root,
        &service,
        &state,
        &marker,
        &sidecars,
        || verify_cache(&cache),
        || Ok(()),
    )?;
    let layout = FreshLayout {
        parent,
        lock,
        root,
        service,
        state,
        marker,
        sidecars,
        records,
    };
    layout.verify()?;
    verify_cache(&cache)?;
    Ok((layout, cache))
}
impl FreshLayout {
    /// Recheck selected catalog separation while this layout remains held.
    pub fn verify_catalog(&self, services: &Path) -> Result<()> {
        self.verify()?;
        catalog_disjoint(&self.parent.path, Some(&self.sidecars.cache), services)?;
        self.verify()
    }
    pub fn cache_directory(&self) -> Result<std::fs::File> {
        self.verify()?;
        readable_directory(&self.sidecars.cache)
    }
    pub fn verify(&self) -> Result<()> {
        check_sidecars(
            &self.parent,
            &self.lock,
            &self.root,
            &self.service,
            &self.state,
            &self.marker,
            &self.sidecars,
        )?;
        self.records.binding.verify(&self.sidecars.binding)?;
        self.records.sentinel.verify(&self.sidecars.sentinel)?;
        if self.records.binding.bytes != self.records.sentinel.bytes {
            return Err(Error::Corrupt);
        }
        let value: Binding =
            serde_json::from_value(crate::decode_bounded_json(&self.records.binding.bytes)?)
                .map_err(|_| Error::Corrupt)?;
        if value != binding_value(&self.parent, &self.root, &self.sidecars, &self.marker)? {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
}
fn present(dir: &Dir, name: &str) -> Result<bool> {
    match dir.symlink_metadata(name) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn optional_dir(parent: &Dir, name: impl AsRef<Path>) -> Result<Option<Dir>> {
    match parent.open_dir_nofollow(name) {
        Ok(dir) => Ok(Some(dir)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::UnsafePath),
    }
}
// Read-only discovery. Ordinary legacy absence needs no private parent ownership.
pub fn discover(workspace: &Path) -> Result<Option<FreshLayout>> {
    let Some(parent) = ParentAuthority::open_discovery(workspace)? else {
        return Ok(None);
    };
    let selected = workspace.file_name().ok_or(Error::UnsafePath)?;
    let intent = parent.intent_name()?;
    let has_intent = present(&parent.dir, &intent)?;
    let Some(root) = optional_dir(&parent.dir, selected)? else {
        parent.verify_visible()?;
        if has_intent {
            return Err(Error::UnsafePath);
        }
        return Ok(None);
    };
    let names = physical_names(&parent, &root)?;
    let states = [
        present(&parent.dir, &names.binding)?,
        present(&parent.dir, &names.sentinel)?,
        present(&parent.dir, &names.cache)?,
    ];
    let service = optional_dir(&root, ".service-lasso")?;
    let state = match &service {
        Some(dir) => optional_dir(dir, "native-state")?,
        None => None,
    };
    let marker_present = match &state {
        Some(dir) => present(dir, MARKER)?,
        None => false,
    };
    if !has_intent && states == [false; 3] && !marker_present {
        parent.verify_visible()?;
        let named = parent
            .dir
            .open_dir_nofollow(selected)
            .map_err(|_| Error::UnsafePath)?;
        if !io::same(&root.dir_metadata()?, &named.dir_metadata()?) {
            return Err(Error::UnsafePath);
        }
        return Ok(None);
    }
    if !has_intent || states != [true; 3] || !marker_present {
        return Err(Error::UnsafePath);
    }
    parent.verify()?;
    let lock = InitLock::open(&parent.dir, &intent)?;
    let service = service.ok_or(Error::UnsafePath)?;
    let state = state.ok_or(Error::UnsafePath)?;
    let marker = Marker::open(&state)?;
    let open_private = |name: &str| -> Result<Dir> {
        let dir = parent
            .dir
            .open_dir_nofollow(name)
            .map_err(|_| Error::UnsafePath)?;
        io::private_owner(&dir.try_clone()?.into_std_file())?;
        Ok(dir)
    };
    let sidecars = Sidecars {
        binding: open_private(&names.binding)?,
        sentinel: open_private(&names.sentinel)?,
        cache: open_private(&names.cache)?,
    };
    let records = PublishedRecords {
        binding: load_record(&sidecars.binding)?,
        sentinel: load_record(&sidecars.sentinel)?,
    };
    let layout = FreshLayout {
        parent,
        lock,
        root,
        service,
        state,
        marker,
        sidecars,
        records,
    };
    layout.verify()?;
    Ok(Some(layout))
}

// A published record remains bound to the file created exclusively by this invocation.
struct RecordFile {
    file: std::fs::File,
    bytes: Vec<u8>,
}
impl RecordFile {
    fn create(dir: &Dir, bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > crate::MAX_BYTES {
            return Err(Error::Oversized);
        }
        if dir.entries()?.next().transpose()?.is_some() {
            return Err(Error::UnsafePath);
        }
        let mut file = io::new_file(dir, "binding.json")?.into_std();
        file.write_all(bytes)?;
        file.sync_all()?;
        io::sync_dir(dir)?;
        let record = Self {
            file,
            bytes: bytes.to_vec(),
        };
        record.verify(dir)?;
        Ok(record)
    }
    fn verify(&self, dir: &Dir) -> Result<()> {
        io::private_owner(&self.file)?;
        let m = self.file.metadata()?;
        if !m.is_file() || m.nlink() != 1 || m.len() != self.bytes.len() as u64 {
            return Err(Error::UnsafePath);
        }
        let mut bytes = vec![0; self.bytes.len()];
        if self.file.read_at(&mut bytes, 0)? != bytes.len() || bytes != self.bytes {
            return Err(Error::UnsafePath);
        }
        let held = cap_std::fs::File::from_std(self.file.try_clone()?).metadata()?;
        if !io::same(&held, &dir.symlink_metadata("binding.json")?) {
            return Err(Error::UnsafePath);
        }
        let mut entries = dir.entries()?;
        if entries
            .next()
            .transpose()?
            .is_none_or(|e| e.file_name() != "binding.json")
            || entries.next().transpose()?.is_some()
        {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
}

// Retain the exclusively created intent itself as the cooperative initialization lock.
struct InitLock {
    file: std::fs::File,
}
impl InitLock {
    fn open(parent: &Dir, name: &str) -> Result<Self> {
        let file = existing_file(parent, name, true)?;
        file.try_lock_exclusive().map_err(|_| Error::Busy)?;
        let lock = Self { file };
        lock.verify(parent, name)?;
        Ok(lock)
    }
    fn create(parent: &Dir, name: &str) -> Result<Self> {
        let mut file = io::new_file(parent, name)?.into_std();
        file.try_lock_exclusive().map_err(|_| Error::Busy)?;
        file.write_all(b"service-lasso.fresh-intent.v1\n")?;
        file.sync_all()?;
        let lock = Self { file };
        lock.verify(parent, name)?;
        io::sync_dir(parent)?;
        Ok(lock)
    }
    fn verify(&self, parent: &Dir, name: &str) -> Result<()> {
        io::private_owner(&self.file)?;
        let metadata = self.file.metadata()?;
        let expected = b"service-lasso.fresh-intent.v1\n";
        let mut contents = [0u8; 30];
        if !metadata.is_file()
            || metadata.nlink() != 1
            || metadata.len() != expected.len() as u64
            || self.file.read_at(&mut contents, 0)? != expected.len()
            || &contents[..expected.len()] != expected
        {
            return Err(Error::UnsafePath);
        }
        let held = cap_std::fs::File::from_std(self.file.try_clone()?).metadata()?;
        if !io::same(&held, &parent.symlink_metadata(name)?) {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }
}

// The caller holds and validates its parent and cooperative initialization lock.
// Linux mkdir does not return an fd; the documented pre-open swap limitation applies.
fn new_private_directory(parent: &Dir, name: &OsStr) -> Result<Dir> {
    new_private_directory_observed(parent, name, || Ok(()))
}
fn new_private_directory_observed(
    parent: &Dir,
    name: &OsStr,
    after_mkdir: impl FnOnce() -> Result<()>,
) -> Result<Dir> {
    let name_bytes = name.as_bytes();
    if name_bytes.is_empty()
        || name_bytes == b"."
        || name_bytes == b".."
        || name_bytes.contains(&b'/')
    {
        return Err(Error::UnsafePath);
    }
    let name_c = CString::new(name_bytes).map_err(|_| Error::UnsafePath)?;
    let parent_file = parent.try_clone()?.into_std_file();
    let rc = unsafe { libc::mkdirat(parent_file.as_raw_fd(), name_c.as_ptr(), 0o700) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    after_mkdir()?;
    let held = parent
        .open_dir_nofollow(name)
        .map_err(|_| Error::UnsafePath)?;
    io::private_owner(&held.try_clone()?.into_std_file())?;
    if held.entries()?.next().transpose()?.is_some()
        || !io::same(&held.dir_metadata()?, &parent.symlink_metadata(name)?)
    {
        return Err(Error::UnsafePath);
    }
    io::sync_dir(parent)?;
    Ok(held)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[test]
    fn generated_fresh_layout_matrix() {
        mountinfo_parser_refuses_nested_and_malformed_entries();
        catalog_overlap_is_refused_before_or_after_creation();
        complete_initializer_retains_layout_and_cache_guard();
        discovery_admits_only_complete_binding_and_preserves_legacy_absence();
        admitted_layout_detects_late_legacy_cache_and_marker_replacement();
        missing_legacy_parent_is_absence_not_a_discovery_failure();
        non_utf8_legacy_name_remains_legacy();
        record_discovery_refuses_fifo_and_replacement();
        publication_positive_and_preexisting_sentinel_refusal();
        publication_refuses_marker_replacement_between_records();
        binding_records_each_physical_identity_and_selected_name();
        simulated_reused_marker_identity_new_nonce_refuses();
        retained_record_refuses_copied_replacement_and_unknown_member();
        injected_cache_member_stops_before_other_sidecars();
        sidecar_conflict_refuses_without_modifying_prior_data();
        physical_names_follow_root_identity_not_selected_spelling();
        marker_and_intent_reopen_require_exact_contents_and_exclusion();
        marker_is_held_and_copied_replacement_refuses();
        state_creation_refuses_preexisting_content();
        root_creation_rechecks_absence_after_begin();
        begin_refuses_existing_root_and_second_initializer();
        parent_replacement_is_observed_before_creation();
        intent_lock_refuses_competitors_replacement_and_hardlinks();
        creates_private_empty_and_refuses_existing_content();
        substituted_symlink_and_populated_directory_are_refused_without_modification();
    }

    fn mountinfo_parser_refuses_nested_and_malformed_entries() {
        let ordinary =
            b"10 1 8:1 / / rw - ext4 /dev/a rw\n11 10 8:1 / /catalog rw - ext4 /dev/a rw\n";
        assert!(inspect_mountinfo(ordinary, Path::new("/catalog")).is_ok());
        let nsfs = b"10 1 0:5 net:[123] /run/netns/a rw - nsfs nsfs rw\n11 10 8:1 / / rw - ext4 /dev/a rw\n";
        assert!(inspect_mountinfo(nsfs, Path::new("/catalog")).is_ok());
        let nested =
            b"10 1 8:1 / / rw - ext4 /dev/a rw\n11 10 8:1 / /catalog/mount rw - ext4 /dev/a rw\n";
        assert!(inspect_mountinfo(nested, Path::new("/catalog")).is_err());
        let escaped =
            b"10 1 8:1 / / rw - ext4 /dev/a rw\n11 10 8:1 / /catalog/a\\040b rw - ext4 /dev/a rw\n";
        assert!(inspect_mountinfo(escaped, Path::new("/catalog")).is_err());
        assert!(inspect_mountinfo(b"malformed\n", Path::new("/catalog")).is_err());
        assert!(
            inspect_mountinfo(b"10 1 8:1 / / rw - ext4 /dev/a rw", Path::new("/catalog")).is_err()
        );
        assert!(
            inspect_mountinfo(
                b"10 1 8:1 / / rw - ext4 /dev/a rw\n\n",
                Path::new("/catalog")
            )
            .is_err()
        );
        assert!(decode_mount_path(b"/catalog/\\999").is_err());
    }

    fn catalog_overlap_is_refused_before_or_after_creation() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        assert!(fresh_catalog_preflight(&workspace, tmp.path()).is_err());
        assert!(!workspace.exists());
        let services = tmp.path().join("services");
        assert!(fresh_catalog_preflight(&workspace, &services).is_ok());
        let other = tmp.path().join("other");
        let (parent, lock) = begin(&other).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let prospective = tmp
            .path()
            .join(physical_names(&parent, &root).unwrap().cache)
            .join("future");
        assert!(check_prospective_catalog(&parent, &root, &prospective).is_err());
        assert!(root.entries().unwrap().next().is_none());
        assert!(!prospective.exists());
        drop(root);
        drop(lock);
        drop(parent);
        let (layout, cache) = initialize(&workspace, &tmp.path().join("services"), Ok, |dir| {
            io::private_owner(dir)
        })
        .unwrap();
        let names = physical_names(&layout.parent, &layout.root).unwrap();
        assert!(layout.verify_catalog(&services).is_ok());
        assert!(layout.verify_catalog(tmp.path()).is_err());
        assert!(
            layout
                .verify_catalog(&tmp.path().join(&names.cache))
                .is_err()
        );
        assert!(
            layout
                .verify_catalog(&tmp.path().join(&names.cache).join("missing"))
                .is_err()
        );
        drop(cache);
    }

    fn complete_initializer_retains_layout_and_cache_guard() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (layout, cache) = initialize(
            &workspace,
            &tmp.path().join("services"),
            |cache| Ok(cache),
            |cache| io::private_owner(cache),
        )
        .unwrap();
        layout.verify().unwrap();
        let native = crate::Workspace::open(&workspace).unwrap();
        native.recover().unwrap();
        drop(native);
        layout.verify().unwrap();
        assert!(discover(&workspace).is_err());
        drop(cache);
        drop(layout);
        reacquire_after_drop(&workspace).verify().unwrap();
    }

    // Parallel tests may fork while another test owns a descriptor. Record any
    // immediate contention, then require a real flock acquisition by deadline.
    fn reacquire_after_drop(workspace: &Path) -> FreshLayout {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut reported = false;
        loop {
            match discover(workspace) {
                Ok(Some(layout)) => return layout,
                Err(Error::Busy) if std::time::Instant::now() < deadline => {
                    if !reported {
                        let name = ParentAuthority::open(workspace)
                            .unwrap()
                            .intent_name()
                            .unwrap();
                        let inode = std::fs::metadata(workspace.parent().unwrap().join(name))
                            .ok()
                            .map(|m| m.ino());
                        let class = std::fs::read_to_string("/proc/locks")
                            .ok()
                            .and_then(|locks| {
                                locks.lines().find_map(|line| {
                                    let f: Vec<_> = line.split_whitespace().collect();
                                    if f.len() < 6
                                        || f[1] != "FLOCK"
                                        || f[5].rsplit(':').next()?.parse::<u64>().ok() != inode
                                    {
                                        return None;
                                    }
                                    Some(if f[4].parse::<u32>().ok() == Some(std::process::id()) {
                                        "same-process"
                                    } else {
                                        "other-process"
                                    })
                                })
                            })
                            .unwrap_or("unobserved");
                        eprintln!("observed immediate intent contention: {class}");
                        reported = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                Err(Error::Busy) => {
                    panic!("intent lock remained busy through observation deadline")
                }
                _ => panic!("fresh layout was not reopened"),
            }
        }
    }

    fn discovery_admits_only_complete_binding_and_preserves_legacy_absence() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o777)).unwrap();
        let legacy = tmp.path().join("legacy");
        std::fs::create_dir(&legacy).unwrap();
        assert!(discover(&legacy).unwrap().is_none());
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let sidecars = prepare_sidecars(&parent, &lock, &root, &service, &state, &marker).unwrap();
        assert!(discover(&workspace).is_err());
        let records = publish_records(
            &parent,
            &lock,
            &root,
            &service,
            &state,
            &marker,
            &sidecars,
            || Ok(()),
            || Ok(()),
        )
        .unwrap();
        assert!(discover(&workspace).is_err()); // initializer still holds the intent lock
        drop(records);
        drop(sidecars);
        drop(marker);
        drop(state);
        drop(service);
        drop(root);
        drop(lock);
        drop(parent);
        let layout = reacquire_after_drop(&workspace);
        layout.verify().unwrap();
        drop(layout);
        std::fs::rename(&workspace, tmp.path().join("renamed")).unwrap();
        assert!(discover(&tmp.path().join("renamed")).is_err());
        std::fs::rename(tmp.path().join("renamed"), &workspace).unwrap();
        let marker_path = workspace.join(".service-lasso/native-state").join(MARKER);
        std::fs::remove_file(marker_path).unwrap();
        assert!(discover(&workspace).is_err());
    }

    fn admitted_layout_detects_late_legacy_cache_and_marker_replacement() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let sidecars = prepare_sidecars(&parent, &lock, &root, &service, &state, &marker).unwrap();
        let records = publish_records(
            &parent,
            &lock,
            &root,
            &service,
            &state,
            &marker,
            &sidecars,
            || Ok(()),
            || Ok(()),
        )
        .unwrap();
        drop(records);
        drop(sidecars);
        drop(marker);
        drop(state);
        drop(service);
        drop(root);
        drop(lock);
        drop(parent);
        let layout = reacquire_after_drop(&workspace);
        std::fs::create_dir(workspace.join(".service-lasso-operators")).unwrap();
        assert!(layout.verify().is_err());
        std::fs::remove_dir(workspace.join(".service-lasso-operators")).unwrap();
        layout.verify().unwrap();
        let path = workspace.join(".service-lasso/native-state").join(MARKER);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::rename(&path, path.with_extension("old")).unwrap();
        std::fs::write(&path, bytes).unwrap();
        assert!(layout.verify().is_err());
    }

    fn missing_legacy_parent_is_absence_not_a_discovery_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let workspace = tmp.path().join("not-created").join("workspace");
        assert!(discover(&workspace).unwrap().is_none());
        assert!(!tmp.path().join("not-created").exists());
        std::os::unix::fs::symlink(
            tmp.path().join("missing-target"),
            tmp.path().join("redirected"),
        )
        .unwrap();
        assert!(discover(&tmp.path().join("redirected/workspace")).is_err());
    }

    fn non_utf8_legacy_name_remains_legacy() {
        use std::os::unix::ffi::OsStringExt;
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let name = std::ffi::OsString::from_vec(vec![0xff]);
        let workspace = tmp.path().join(name);
        std::fs::create_dir(&workspace).unwrap();
        assert!(discover(&workspace).unwrap().is_none());
    }

    fn record_discovery_refuses_fifo_and_replacement() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let dir = io::root(tmp.path()).unwrap();
        let name = CString::new(tmp.path().join("binding.json").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(load_record(&dir).is_err());
        std::fs::remove_file(tmp.path().join("binding.json")).unwrap();
        let written = RecordFile::create(&dir, b"bound-record").unwrap();
        let reopened = load_record(&dir).unwrap();
        std::fs::rename(tmp.path().join("binding.json"), tmp.path().join("old")).unwrap();
        std::fs::write(tmp.path().join("binding.json"), b"bound-record").unwrap();
        assert!(written.verify(&dir).is_err());
        assert!(reopened.verify(&dir).is_err());
    }

    fn publication_positive_and_preexisting_sentinel_refusal() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let (parent, lock) = begin(&tmp.path().join("fresh")).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let sidecars = prepare_sidecars(&parent, &lock, &root, &service, &state, &marker).unwrap();
        let names = physical_names(&parent, &root).unwrap();
        std::fs::write(
            tmp.path().join(&names.sentinel).join("foreign"),
            b"preserve",
        )
        .unwrap();
        assert!(
            publish_records(
                &parent,
                &lock,
                &root,
                &service,
                &state,
                &marker,
                &sidecars,
                || Ok(()),
                || Ok(())
            )
            .is_err()
        );
        assert!(sidecars.binding.entries().unwrap().next().is_none());
        std::fs::remove_file(tmp.path().join(&names.sentinel).join("foreign")).unwrap();
        let records = publish_records(
            &parent,
            &lock,
            &root,
            &service,
            &state,
            &marker,
            &sidecars,
            || Ok(()),
            || Ok(()),
        )
        .unwrap();
        records.binding.verify(&sidecars.binding).unwrap();
        records.sentinel.verify(&sidecars.sentinel).unwrap();
    }

    fn publication_refuses_marker_replacement_between_records() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let sidecars = prepare_sidecars(&parent, &lock, &root, &service, &state, &marker).unwrap();
        let path = workspace.join(".service-lasso/native-state").join(MARKER);
        let result = publish_records(
            &parent,
            &lock,
            &root,
            &service,
            &state,
            &marker,
            &sidecars,
            || Ok(()),
            || {
                std::fs::rename(&path, path.with_extension("old"))?;
                std::fs::write(&path, &marker.bytes)?;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(
            std::fs::read(path.with_extension("old")).unwrap(),
            marker.bytes
        );
        assert!(sidecars.sentinel.entries().unwrap().next().is_none());
        assert!(sidecars.binding.open("binding.json").is_ok());
    }

    fn binding_records_each_physical_identity_and_selected_name() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let (parent, lock) = begin(&tmp.path().join("fresh")).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let sidecars = prepare_sidecars(&parent, &lock, &root, &service, &state, &marker).unwrap();
        let binding = binding_value(&parent, &root, &sidecars, &marker).unwrap();
        assert_eq!(binding.selected_name, "fresh");
        assert_eq!(binding.nonce.len(), 64);
        // Simulate reused physical IDs with a different newly generated nonce.
        let mut reused_identity = binding.clone();
        reused_identity.nonce = if binding.nonce == "0".repeat(64) {
            "1".repeat(64)
        } else {
            "0".repeat(64)
        };
        assert!(reused_identity != binding);
        let ids = [
            &binding.parent,
            &binding.root,
            &binding.cache,
            &binding.binding,
            &binding.sentinel,
            &binding.marker,
        ];
        assert_eq!(
            ids.iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            ids.len()
        );
        let bytes = serde_json::to_vec(&binding).unwrap();
        assert!(serde_json::from_slice::<Binding>(&bytes).unwrap() == binding);
    }

    fn simulated_reused_marker_identity_new_nonce_refuses() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (layout, cache) = initialize(&workspace, &tmp.path().join("services"), Ok, |dir| {
            io::private_owner(dir)
        })
        .unwrap();
        let marker_path = workspace.join(".service-lasso/native-state").join(MARKER);
        let prior = std::fs::metadata(&marker_path).unwrap();
        let binding_before = layout.records.binding.bytes.clone();
        let sentinel_before = layout.records.sentinel.bytes.clone();
        let names = physical_names(&layout.parent, &layout.root).unwrap();
        let mut changed = layout.marker.bytes.clone();
        changed[1] = if changed[1] == b'0' { b'1' } else { b'0' };
        drop(cache);
        drop(layout);
        // Test-only simulation: retain the physical inode while changing the nonce.
        std::fs::write(&marker_path, &changed).unwrap();
        let after = std::fs::metadata(&marker_path).unwrap();
        assert_eq!((prior.dev(), prior.ino()), (after.dev(), after.ino()));
        assert!(discover(&workspace).is_err());
        assert_eq!(std::fs::read(&marker_path).unwrap(), changed);
        assert_eq!(
            std::fs::read(tmp.path().join(names.binding).join("binding.json")).unwrap(),
            binding_before
        );
        assert_eq!(
            std::fs::read(tmp.path().join(names.sentinel).join("binding.json")).unwrap(),
            sentinel_before
        );
    }

    fn retained_record_refuses_copied_replacement_and_unknown_member() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let dir = io::root(tmp.path()).unwrap();
        let record = RecordFile::create(&dir, b"bound-record").unwrap();
        assert!(RecordFile::create(&dir, b"overwrite").is_err());
        std::fs::write(tmp.path().join("unknown"), b"preserve").unwrap();
        assert!(record.verify(&dir).is_err());
        std::fs::remove_file(tmp.path().join("unknown")).unwrap();
        std::fs::rename(tmp.path().join("binding.json"), tmp.path().join("old")).unwrap();
        std::fs::write(tmp.path().join("binding.json"), b"bound-record").unwrap();
        std::fs::set_permissions(
            tmp.path().join("binding.json"),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert!(record.verify(&dir).is_err());
        assert_eq!(
            std::fs::read(tmp.path().join("old")).unwrap(),
            b"bound-record"
        );
    }

    fn injected_cache_member_stops_before_other_sidecars() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let (parent, lock) = begin(&tmp.path().join("fresh")).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let names = physical_names(&parent, &root).unwrap();
        let result =
            prepare_sidecars_inner(&parent, &lock, &root, &service, &state, &marker, || {
                std::fs::write(tmp.path().join(&names.cache).join("foreign"), b"preserve")?;
                Ok(())
            });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read(tmp.path().join(&names.cache).join("foreign")).unwrap(),
            b"preserve"
        );
        assert!(!tmp.path().join(names.binding).exists());
        assert!(!tmp.path().join(names.sentinel).exists());
    }

    fn sidecar_conflict_refuses_without_modifying_prior_data() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        let names = physical_names(&parent, &root).unwrap();
        std::fs::create_dir(tmp.path().join(&names.sentinel)).unwrap();
        std::fs::write(tmp.path().join(&names.sentinel).join("keep"), b"preserve").unwrap();
        assert!(prepare_sidecars(&parent, &lock, &root, &service, &state, &marker).is_err());
        assert!(!tmp.path().join(&names.binding).exists());
        assert!(!tmp.path().join(&names.cache).exists());
        assert_eq!(
            std::fs::read(tmp.path().join(names.sentinel).join("keep")).unwrap(),
            b"preserve"
        );
    }

    fn physical_names_follow_root_identity_not_selected_spelling() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let original = physical_names(&parent, &root).unwrap();
        std::fs::rename(&workspace, tmp.path().join("renamed")).unwrap();
        let renamed = ParentAuthority::open(&tmp.path().join("renamed")).unwrap();
        let same = physical_names(&renamed, &root).unwrap();
        assert_eq!(original.binding, same.binding);
        assert_eq!(original.sentinel, same.sentinel);
        assert_eq!(original.cache, same.cache);
        assert_ne!(
            parent.intent_name().unwrap(),
            renamed.intent_name().unwrap()
        );
        assert!(check_root(&parent, &lock, &root).is_err());
    }

    fn marker_and_intent_reopen_require_exact_contents_and_exclusion() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let (parent, lock) = begin(&tmp.path().join("fresh")).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        assert!(InitLock::open(&parent.dir, &parent.intent_name().unwrap()).is_err());
        let reopened = Marker::open(&state).unwrap();
        assert_eq!(reopened.bytes, marker.bytes);
        drop(lock);
        let reopened_lock = InitLock::open(&parent.dir, &parent.intent_name().unwrap()).unwrap();
        reopened_lock
            .verify(&parent.dir, &parent.intent_name().unwrap())
            .unwrap();
        std::fs::write(
            tmp.path()
                .join("fresh/.service-lasso/native-state")
                .join(MARKER),
            b"bad",
        )
        .unwrap();
        assert!(Marker::open(&state).is_err());
    }

    fn marker_is_held_and_copied_replacement_refuses() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (service, state) = create_state(&parent, &lock, &root).unwrap();
        let marker = Marker::create(&parent, &lock, &root, &service, &state).unwrap();
        marker.verify(&state).unwrap();
        assert!(Marker::create(&parent, &lock, &root, &service, &state).is_err());
        let path = workspace.join(".service-lasso/native-state").join(MARKER);
        std::fs::hard_link(&path, path.with_extension("alias")).unwrap();
        assert!(marker.verify(&state).is_err());
        std::fs::remove_file(path.with_extension("alias")).unwrap();
        std::fs::rename(&path, path.with_extension("old")).unwrap();
        std::fs::write(&path, &marker.bytes).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(marker.verify(&state).is_err());
        assert_eq!(
            std::fs::read(path.with_extension("old")).unwrap(),
            marker.bytes
        );
    }

    fn state_creation_refuses_preexisting_content() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        std::fs::create_dir(workspace.join(".service-lasso")).unwrap();
        std::fs::write(workspace.join(".service-lasso/keep"), b"preserve").unwrap();
        assert!(create_state(&parent, &lock, &root).is_err());
        assert_eq!(
            std::fs::read(workspace.join(".service-lasso/keep")).unwrap(),
            b"preserve"
        );
        let workspace = tmp.path().join("other");
        let (parent, lock) = begin(&workspace).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        let (_service, state) = create_state(&parent, &lock, &root).unwrap();
        assert!(state.entries().unwrap().next().is_none());
    }

    fn root_creation_rechecks_absence_after_begin() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = tmp.path().join("fresh");
        let (parent, lock) = begin(&workspace).unwrap();
        std::fs::create_dir(&workspace).unwrap();
        std::fs::write(workspace.join("keep"), b"preserve").unwrap();
        assert!(create_root(&parent, &lock).is_err());
        assert_eq!(std::fs::read(workspace.join("keep")).unwrap(), b"preserve");
        let other = tmp.path().join("other");
        let (parent, lock) = begin(&other).unwrap();
        let root = create_root(&parent, &lock).unwrap();
        assert!(root.entries().unwrap().next().is_none());
    }

    fn begin_refuses_existing_root_and_second_initializer() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let existing = tmp.path().join("existing");
        std::fs::create_dir(&existing).unwrap();
        std::fs::write(existing.join("keep"), b"preserve").unwrap();
        assert!(begin(&existing).is_err());
        assert_eq!(std::fs::read(existing.join("keep")).unwrap(), b"preserve");
        let workspace = tmp.path().join("fresh");
        let (_parent, _lock) = begin(&workspace).unwrap();
        assert!(begin(&workspace).is_err());
    }

    fn parent_replacement_is_observed_before_creation() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let parent_path = tmp.path().join("parent");
        std::fs::create_dir(&parent_path).unwrap();
        std::fs::set_permissions(&parent_path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let parent = ParentAuthority::open(&parent_path.join("workspace")).unwrap();
        let intent = parent.intent_name().unwrap();
        std::fs::rename(&parent_path, tmp.path().join("moved")).unwrap();
        std::fs::create_dir(&parent_path).unwrap();
        std::fs::set_permissions(&parent_path, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(parent.verify().is_err());
        assert!(!parent_path.join(&intent).exists());
        assert!(!tmp.path().join("moved").join(intent).exists());
    }

    fn intent_lock_refuses_competitors_replacement_and_hardlinks() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let parent = io::root(tmp.path()).unwrap();
        let lock = InitLock::create(&parent, "intent").unwrap();
        assert!(InitLock::create(&parent, "intent").is_err());
        std::fs::hard_link(tmp.path().join("intent"), tmp.path().join("alias")).unwrap();
        assert!(lock.verify(&parent, "intent").is_err());
        std::fs::remove_file(tmp.path().join("alias")).unwrap();
        lock.verify(&parent, "intent").unwrap();
        std::fs::rename(tmp.path().join("intent"), tmp.path().join("old")).unwrap();
        std::fs::write(
            tmp.path().join("intent"),
            b"service-lasso.fresh-intent.v1\n",
        )
        .unwrap();
        assert!(lock.verify(&parent, "intent").is_err());
        assert_eq!(
            std::fs::read(tmp.path().join("old")).unwrap(),
            b"service-lasso.fresh-intent.v1\n"
        );
    }

    fn creates_private_empty_and_refuses_existing_content() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let parent = io::root(tmp.path()).unwrap();
        let held = new_private_directory(&parent, OsStr::new("new")).unwrap();
        assert_eq!(
            held.try_clone()
                .unwrap()
                .into_std_file()
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
        std::fs::write(tmp.path().join("new/keep"), b"foreign").unwrap();
        assert!(new_private_directory(&parent, OsStr::new("new")).is_err());
        assert_eq!(
            std::fs::read(tmp.path().join("new/keep")).unwrap(),
            b"foreign"
        );
    }
    fn substituted_symlink_and_populated_directory_are_refused_without_modification() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let parent = io::root(tmp.path()).unwrap();
        let foreign = tempfile::tempdir().unwrap();
        std::fs::write(foreign.path().join("keep"), b"foreign").unwrap();
        let result = new_private_directory_observed(&parent, OsStr::new("link"), || {
            std::fs::rename(tmp.path().join("link"), tmp.path().join("displaced"))?;
            symlink(foreign.path(), tmp.path().join("link"))?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read(foreign.path().join("keep")).unwrap(),
            b"foreign"
        );
        std::fs::create_dir(tmp.path().join("foreign-dir")).unwrap();
        std::fs::set_permissions(
            tmp.path().join("foreign-dir"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        std::fs::write(tmp.path().join("foreign-dir/keep"), b"foreign").unwrap();
        let result = new_private_directory_observed(&parent, OsStr::new("populated"), || {
            std::fs::rename(
                tmp.path().join("populated"),
                tmp.path().join("displaced-populated"),
            )?;
            std::fs::rename(tmp.path().join("foreign-dir"), tmp.path().join("populated"))?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read(tmp.path().join("populated/keep")).unwrap(),
            b"foreign"
        );
    }
}
