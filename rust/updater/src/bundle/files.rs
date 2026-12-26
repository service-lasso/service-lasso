//! Descriptor-relative installation files. No caller-controlled relative paths.
use super::*;
use cap_fs_ext::{
    DirExt, FollowSymlinks, MetadataExt as PortableMetadata, OpenOptionsFollowExt,
    OpenOptionsSyncExt,
};
#[cfg(any(unix, windows))]
use cap_std::fs::MetadataExt as NativeMetadata;
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
}
fn identity(meta: &Metadata) -> Identity {
    Identity {
        device: PortableMetadata::dev(meta),
        inode: PortableMetadata::ino(meta),
    }
}
fn regular(meta: &Metadata, max: u64, links: u64) -> Result<()> {
    ensure!(
        meta.is_file() && meta.len() <= max && PortableMetadata::nlink(meta) == links,
        "invalid installation file"
    );
    #[cfg(windows)]
    ensure!(
        meta.file_attributes() & 0x400 == 0,
        "redirected installation file"
    );
    Ok(())
}
fn safe(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 128
            && name != "."
            && name != ".."
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "invalid installation name"
    );
    Ok(())
}
fn traverse(path: &Path) -> Result<Dir> {
    ensure!(path.is_absolute(), "absolute installation root required");
    let mut anchor = PathBuf::new();
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                #[cfg(windows)]
                ensure!(
                    matches!(prefix.kind(), std::path::Prefix::Disk(_)),
                    "unsupported installation root"
                );
                anchor.push(prefix.as_os_str());
            }
            Component::RootDir => anchor.push(component.as_os_str()),
            Component::Normal(name) => names.push(name),
            _ => anyhow::bail!("redirected installation root"),
        }
    }
    let mut dir = Dir::open_ambient_dir(anchor, cap_std::ambient_authority())?;
    for name in names {
        dir = dir.open_dir_nofollow(name)?;
    }
    Ok(dir)
}
pub(super) struct Files {
    path: PathBuf,
    dir: Dir,
    id: Identity,
}
impl Files {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let dir = traverse(path)?;
        let id = identity(&dir.dir_metadata()?);
        Ok(Self {
            path: path.into(),
            dir,
            id,
        })
    }
    pub(super) fn runtime_path(&self, nonce: &str) -> PathBuf {
        self.path.join(format!(".bundle-runtime-{nonce}"))
    }
    pub(super) fn held_identity(&self, file: &File, id: &Identity) -> Result<bool> {
        Ok(identity(&file.metadata()?) == *id)
    }
    pub(super) fn profile(
        &self,
        nonce: &str,
        fingerprint: &str,
    ) -> Result<lasso_state::ArtifactProfile> {
        self.check()?;
        let name = format!(".bundle-runtime-{nonce}");
        Ok(lasso_state::ArtifactProfile::create(
            &self.dir,
            &self.path.join(&name),
            &name,
            nonce,
            fingerprint,
        )?)
    }
    pub(super) fn inventory(&self) -> Result<Vec<String>> {
        self.check()?;
        let mut names = Vec::new();
        for entry in self.dir.entries()? {
            let name = entry?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid materialization name"))?;
            safe(&name)?;
            names.push(name);
        }
        names.sort();
        Ok(names)
    }
    pub(super) fn check(&self) -> Result<()> {
        #[cfg(unix)]
        ensure!(
            self.dir.dir_metadata()?.mode() & 0o077 == 0,
            "nonprivate installation directory"
        );
        ensure!(
            identity(&traverse(&self.path)?.dir_metadata()?) == self.id,
            "installation directory changed"
        );
        Ok(())
    }
    fn owned(&self, meta: &Metadata) -> Result<()> {
        #[cfg(unix)]
        ensure!(
            meta.uid() == self.dir.dir_metadata()?.uid() && meta.mode() & 0o077 == 0,
            "nonprivate installation file"
        );
        let _ = meta;
        Ok(())
    }
    pub(super) fn exists(&self, name: &str) -> Result<bool> {
        self.check()?;
        safe(name)?;
        match self.dir.symlink_metadata(name) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    pub(super) fn create(&self, name: &str) -> Result<(File, Identity)> {
        self.check()?;
        safe(name)?;
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No)
            .nonblock(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.share_mode(7);
        }
        let file = self.dir.open_with(name, &options)?;
        let meta = file.metadata()?;
        regular(&meta, 0, 1)?;
        self.owned(&meta)?;
        let id = identity(&meta);
        ensure!(
            identity(&self.dir.symlink_metadata(name)?) == id,
            "incoming installation file changed"
        );
        Ok((file, id))
    }
    pub(super) fn write(
        &self,
        file: &mut File,
        name: &str,
        id: &Identity,
        bytes: &[u8],
    ) -> Result<()> {
        self.check()?;
        ensure!(
            &identity(&self.dir.symlink_metadata(name)?) == id
                && identity(&file.metadata()?) == *id,
            "incoming installation file changed"
        );
        file.write_all(bytes)?;
        file.sync_all()?;
        self.check()?;
        ensure!(
            &identity(&self.dir.symlink_metadata(name)?) == id,
            "incoming installation file changed"
        );
        Ok(())
    }
    pub(super) fn runtime_mode(file: &File, executable: bool) -> Result<()> {
        #[cfg(unix)]
        {
            let expected = if executable { 0o500 } else { 0o400 };
            ensure!(
                file.metadata()?.mode() & 0o7777 == expected,
                "materialized member permissions changed"
            );
        }
        #[cfg(not(unix))]
        let _ = (file, executable);
        Ok(())
    }
    pub(super) fn read_runtime(
        &self,
        name: &str,
        id: &Identity,
        expected: &FileIdentity,
    ) -> Result<File> {
        let (file, _) = self.read(name, id, expected.size, &expected.sha256, 1)?;
        Self::runtime_mode(&file, expected.executable)?;
        Ok(file)
    }
    pub(super) fn read(
        &self,
        name: &str,
        id: &Identity,
        size: u64,
        sha: &str,
        links: u64,
    ) -> Result<(File, Vec<u8>)> {
        self.check()?;
        safe(name)?;
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No).nonblock(true);
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        let mut file = self.dir.open_with(name, &options)?;
        let meta = file.metadata()?;
        regular(&meta, size, links)?;
        self.owned(&meta)?;
        ensure!(
            meta.len() == size
                && identity(&meta) == *id
                && identity(&self.dir.symlink_metadata(name)?) == *id,
            "installed archive changed"
        );
        let mut bytes = Vec::new();
        Read::by_ref(&mut file)
            .take(size + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == size && crate::digest(&bytes) == sha,
            "installed archive digest changed"
        );
        file.seek(SeekFrom::Start(0))?;
        self.check()?;
        ensure!(
            identity(&self.dir.symlink_metadata(name)?) == *id,
            "installed archive changed"
        );
        Ok((file, bytes))
    }
    pub(super) fn publish(&self, incoming: &str, id: &Identity, destination: &str) -> Result<()> {
        self.check()?;
        safe(incoming)?;
        safe(destination)?;
        ensure!(
            !self.exists(destination)? && identity(&self.dir.symlink_metadata(incoming)?) == *id,
            "installation publication occupied"
        );
        self.dir.hard_link(incoming, &self.dir, destination)?;
        ensure!(
            identity(&self.dir.symlink_metadata(destination)?) == *id,
            "installation publication changed"
        );
        self.sync()
    }
    pub(super) fn remove(&self, name: &str, id: &Identity, max: u64, links: u64) -> Result<()> {
        self.check()?;
        safe(name)?;
        let meta = self.dir.symlink_metadata(name)?;
        regular(&meta, max, links)?;
        self.owned(&meta)?;
        ensure!(identity(&meta) == *id, "foreign installation file");
        self.dir.remove_file(name)?;
        self.sync()
    }
    pub(super) fn remove_runtime_member(
        &self,
        name: &str,
        id: &Identity,
        expected: &FileIdentity,
    ) -> Result<()> {
        drop(self.read_runtime(name, id, expected)?);
        self.remove(name, id, expected.size, 1)
    }
    #[cfg(unix)]
    pub(super) fn remove_empty_runtime_directory(&self) -> Result<()> {
        self.check()?;
        ensure!(
            self.inventory()?.is_empty(),
            "unknown retirement entries retained"
        );
        self.check()?;
        self.dir.try_clone()?.remove_open_dir()?;
        Ok(())
    }
    pub(super) fn sync(&self) -> Result<()> {
        #[cfg(unix)]
        self.dir.open(".")?.sync_all()?;
        Ok(())
    }
}
