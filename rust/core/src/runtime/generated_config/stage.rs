//! Held Linux descriptors for a newly written private generation only.
use super::*;
use std::{
    ffi::CString,
    io::{Read, Seek, SeekFrom, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::MetadataExt,
    },
};
const DIRECTORY: i32 = 0x10000;
const NOFOLLOW: i32 = 0x20000;
const CLOEXEC: i32 = 0x80000;
const NONBLOCK: i32 = 0x800;
unsafe extern "C" {
    fn geteuid() -> u32;
    fn openat(dir: i32, path: *const std::ffi::c_char, flags: i32, mode: u32) -> i32;
    fn mkdirat(dir: i32, path: *const std::ffi::c_char, mode: u32) -> i32;
    fn renameat2(
        old: i32,
        source: *const std::ffi::c_char,
        new: i32,
        target: *const std::ffi::c_char,
        flags: u32,
    ) -> i32;
}
fn opened(parent: &fs::File, name: &str, flags: i32, mode: u32) -> Result<fs::File> {
    let name = CString::new(name)?;
    let fd = unsafe {
        openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | NOFOLLOW | CLOEXEC | NONBLOCK,
            mode,
        )
    };
    ensure!(fd >= 0, "generated descriptor unavailable");
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}
pub(super) fn directory_at(parent: &fs::File, name: &str) -> Result<fs::File> {
    ensure!(
        !name.is_empty() && !matches!(name, "." | "..") && !name.contains('/'),
        "unsafe generated directory name"
    );
    let file = opened(parent, name, DIRECTORY, 0)?;
    ensure!(file.metadata()?.is_dir(), "generated directory unavailable");
    Ok(file)
}
pub(super) fn absolute(path: &Path) -> Result<fs::File> {
    ensure!(path.is_absolute(), "absolute generated root required");
    let mut dir = fs::File::open("/")?;
    for component in path.components().skip(1) {
        let std::path::Component::Normal(name) = component else {
            bail!("invalid generated root")
        };
        dir = directory_at(&dir, name.to_str().context("non-Unicode generated root")?)?;
    }
    Ok(dir)
}
type DirectoryStamp = (u64, u64, u64, u32, u32, u32, u64, i64, i64, i64, i64);
fn directory_stamp(file: &fs::File) -> Result<DirectoryStamp> {
    let m = file.metadata()?;
    Ok((
        m.dev(),
        m.ino(),
        m.nlink(),
        m.mode(),
        m.uid(),
        m.gid(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    ))
}
fn private_directory(file: &fs::File) -> Result<()> {
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_dir()
            && metadata.uid() == unsafe { geteuid() }
            && metadata.mode() & 0o7777 == 0o700,
        "generated directory privacy changed"
    );
    Ok(())
}
fn owned_parent(file: &fs::File) -> Result<()> {
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_dir() && metadata.uid() == unsafe { geteuid() } && metadata.mode() & 0o022 == 0,
        "generated parent custody changed"
    );
    Ok(())
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    dev: u64,
    ino: u64,
}
impl Identity {
    pub(super) fn held(file: &fs::File) -> Result<Self> {
        let m = file.metadata()?;
        Ok(Self {
            dev: m.dev(),
            ino: m.ino(),
        })
    }
    pub(super) fn valid(&self) -> bool {
        self.ino != 0
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct FileFact {
    pub(super) path: String,
    pub(super) size: u64,
    pub(super) sha256: String,
    identity: Identity,
    modified: (i64, i64),
    changed: (i64, i64),
}
impl FileFact {
    fn held(path: &str, file: &fs::File, sha256: String) -> Result<Self> {
        let m = file.metadata()?;
        ensure!(
            m.is_file()
                && m.nlink() == 1
                && m.mode() & 0o7777 == 0o600
                && m.uid() == unsafe { geteuid() },
            "generated file custody changed"
        );
        Ok(Self {
            path: path.into(),
            size: m.len(),
            sha256,
            identity: Identity::held(file)?,
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
    pub(super) fn valid(&self) -> bool {
        !self.path.is_empty()
            && self.path.len() <= 512
            && self.path.split('/').all(|p| super::part(p).is_ok())
            && self.size <= 1024 * 1024
            && hex(&self.sha256)
            && self.identity.valid()
            && (0..1_000_000_000).contains(&self.modified.1)
            && (0..1_000_000_000).contains(&self.changed.1)
    }
    fn verify(&self, file: &mut fs::File) -> Result<()> {
        ensure!(
            *self == Self::held(&self.path, file, self.sha256.clone())?,
            "generated file identity changed"
        );
        file.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        (&mut *file).take(self.size + 1).read_to_end(&mut bytes)?;
        let valid = bytes.len() as u64 == self.size && hash(&bytes) == self.sha256;
        bytes.fill(0);
        ensure!(
            valid && *self == Self::held(&self.path, file, self.sha256.clone())?,
            "generated file changed"
        );
        Ok(())
    }
}
pub(super) struct Stage {
    pub(super) name: String,
    pub(super) identity: Identity,
    parent: fs::File,
    root: fs::File,
    directories: BTreeMap<String, fs::File>,
    files: Vec<(FileFact, fs::File)>,
    published: bool,
    accepted: bool,
}
impl Stage {
    pub(super) fn write(parent: fs::File, config: &Config) -> Result<Self> {
        owned_parent(&parent)?;
        let mut parents = BTreeSet::new();
        for (relative, _) in config.generated_files() {
            let path = relative.to_str().context("non-Unicode generated path")?;
            ensure!(
                !path.is_empty() && path.len() <= 512,
                "generated receipt path limit"
            );
            let mut prefix = String::new();
            let pieces = path.split('/').collect::<Vec<_>>();
            for piece in &pieces[..pieces.len() - 1] {
                part(piece)?;
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(piece);
                parents.insert(prefix.clone());
            }
        }
        ensure!(parents.len() <= 256, "generated directory receipt limit");
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce)?;
        let name = format!(
            "generated-stage-{}",
            nonce.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        let c_name = CString::new(name.as_str())?;
        ensure!(
            unsafe { mkdirat(parent.as_raw_fd(), c_name.as_ptr(), 0o700) } == 0,
            "generated stage unavailable"
        );
        let root = directory_at(&parent, &name)?;
        let identity = Identity::held(&root)?;
        let mut stage = Self {
            name,
            identity,
            parent,
            root,
            directories: BTreeMap::new(),
            files: Vec::new(),
            published: false,
            accepted: false,
        };
        for (relative, text) in config.generated_files() {
            let path = relative.to_str().context("non-Unicode generated path")?;
            let mut dir = stage.root.try_clone()?;
            let mut prefix = String::new();
            let pieces = path.split('/').collect::<Vec<_>>();
            for piece in &pieces[..pieces.len() - 1] {
                part(piece)?;
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(piece);
                if let Some(held) = stage.directories.get(&prefix) {
                    dir = held.try_clone()?;
                } else {
                    let name = CString::new(*piece)?;
                    ensure!(
                        unsafe { mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o700) } == 0,
                        "generated directory collision"
                    );
                    dir = directory_at(&dir, piece)?;
                    stage.directories.insert(prefix.clone(), dir.try_clone()?);
                }
            }
            let leaf = pieces.last().context("missing generated leaf")?;
            part(leaf)?;
            let mut file = opened(&dir, leaf, 2 | 0x40 | 0x80, 0o600)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            let fact = FileFact::held(path, &file, hash(text.as_bytes()))?;
            ensure!(fact.valid(), "invalid generated writer fact");
            stage.files.push((fact, file));
        }
        for name in ["data", ".state"] {
            if !stage.directories.contains_key(name) {
                let c_name = CString::new(name)?;
                ensure!(
                    unsafe { mkdirat(stage.root.as_raw_fd(), c_name.as_ptr(), 0o700) } == 0,
                    "generated private directory collision"
                );
                stage
                    .directories
                    .insert(name.into(), directory_at(&stage.root, name)?);
            }
        }
        for dir in stage.directories.values().rev() {
            dir.sync_all()?;
        }
        stage.root.sync_all()?;
        stage.parent.sync_all()?;
        stage.verify()?;
        Ok(stage)
    }
    pub(super) fn facts(&self) -> Vec<FileFact> {
        self.files.iter().map(|(fact, _)| fact.clone()).collect()
    }
    pub(super) fn verify(&mut self) -> Result<()> {
        let directories = std::iter::once(&self.root)
            .chain(self.directories.values())
            .chain(std::iter::once(&self.parent))
            .collect::<Vec<_>>();
        let before = directories
            .iter()
            .map(|file| directory_stamp(file))
            .collect::<Result<Vec<_>>>()?;
        owned_parent(&self.parent)?;
        private_directory(&self.root)?;
        for directory in self.directories.values() {
            private_directory(directory)?;
        }
        let mut expected: BTreeMap<String, BTreeSet<std::ffi::OsString>> = BTreeMap::new();
        expected.insert(String::new(), BTreeSet::new());
        for path in self
            .directories
            .keys()
            .chain(self.files.iter().map(|(fact, _)| &fact.path))
        {
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
            expected
                .entry(parent.into())
                .or_default()
                .insert(name.into());
        }
        for (name, directory) in std::iter::once(("", &self.root)).chain(
            self.directories
                .iter()
                .map(|(name, file)| (name.as_str(), file)),
        ) {
            let desired = expected.get(name).cloned().unwrap_or_default();
            let mut seen = BTreeSet::new();
            for entry in fs::read_dir(format!("/proc/self/fd/{}", directory.as_raw_fd()))? {
                let name = entry?.file_name();
                ensure!(
                    seen.len() < desired.len() && desired.contains(&name) && seen.insert(name),
                    "unexpected generated entry"
                );
            }
            ensure!(seen == desired, "generated entry missing");
        }
        ensure!(
            Identity::held(&directory_at(&self.parent, &self.name)?)? == self.identity,
            "generated stage replaced"
        );
        for (path, held) in &self.directories {
            let mut named = self.root.try_clone()?;
            for piece in path.split('/') {
                named = directory_at(&named, piece)?;
            }
            ensure!(
                Identity::held(&named)? == Identity::held(held)?,
                "generated directory replaced"
            );
        }
        for (fact, file) in &mut self.files {
            fact.verify(file)?;
            let mut dir = self.root.try_clone()?;
            let pieces = fact.path.split('/').collect::<Vec<_>>();
            for piece in &pieces[..pieces.len() - 1] {
                dir = directory_at(&dir, piece)?;
            }
            let named = opened(&dir, pieces[pieces.len() - 1], 0, 0)?;
            ensure!(
                Identity::held(&named)? == fact.identity,
                "generated name replaced"
            );
        }
        for (file, stamp) in directories.iter().zip(before) {
            ensure!(
                directory_stamp(file)? == stamp,
                "generated directory changed during verification"
            );
        }
        Ok(())
    }
    pub(super) fn parent_identity(&self) -> Result<Identity> {
        Identity::held(&self.parent)
    }
    pub(super) fn accepted_as(&self, target: &str) -> bool {
        self.published && self.accepted && self.name == target
    }
    pub(super) fn ambiguous(&self) -> bool {
        self.published && !self.accepted
    }
    pub(super) fn publish(&mut self, target: &str) -> Result<()> {
        self.publish_after(target, || Ok(()))
    }
    pub(super) fn publish_after(
        &mut self,
        target: &str,
        after: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.publish_checked(target, || Ok(()), after)
    }
    pub(super) fn publish_checked(
        &mut self,
        target: &str,
        before: impl FnOnce() -> Result<()>,
        after: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        ensure!(!self.published, "generated publication already attempted");
        part(target)?;
        self.verify()?;
        let source = CString::new(self.name.as_str())?;
        let destination = CString::new(target)?;
        before()?;
        ensure!(
            unsafe {
                renameat2(
                    self.parent.as_raw_fd(),
                    source.as_ptr(),
                    self.parent.as_raw_fd(),
                    destination.as_ptr(),
                    1,
                )
            } == 0,
            "generated destination unavailable"
        );
        self.name = target.into();
        self.published = true;
        after()?;
        self.parent.sync_all()?;
        self.verify()?;
        self.accepted = true;
        Ok(())
    }
}
